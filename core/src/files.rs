//! The `files` capability: sending files and folders between paired devices.
//!
//! - The sender offers a transfer on the control stream (`files.offer {transfer, items}`); folders
//!   are sent as their files with relative names (`folder/sub/file.txt`).
//! - The receiver accepts automatically when `auto_accept` is on (the default between paired
//!   devices), otherwise when the user calls `accept_transfer` (`files.accept`) or declines
//!   (`files.decline`).
//! - The receiver then pulls each file on its own data stream, `files.get {transfer, item,
//!   offset}`, one after the other, and reports completion with `files.done`. Pulling lets the
//!   receiver resume: an interrupted file is asked for again from the bytes it already holds, when
//!   the device is connected again (for up to 10 minutes; the transfer stays `transferring` with
//!   `error` saying it waits).
//! - Either side cancels with `files.cancel`; a running stream is reset and partial data deleted.
//! - Progress (`transfer_changed`) is emitted at most four times a second per transfer, and on
//!   every state change.
//! - **Writing.** Received files go through a `TransferWriter`. The built-in one
//!   (`DirTransferWriter`) writes into `receive_dir`: partial data in
//!   `<receive_dir>/.axihub-partial/`, then the finished file is moved to its sanitised name,
//!   never overwriting (`name (1).ext`), never outside `receive_dir`. Android supplies its own
//!   writer (MediaStore Downloads) through `set_transfer_writer`; the core still sanitises the name
//!   it hands over.
//! - **Reading.** Desktop shells send paths (`send_files`); Android, whose shared items are
//!   content URIs, sends through a `TransferSource` callback (`send_streams`).
//! - **Storage** (0.6.0, `browse.rs`). `storage_fetch` makes an incoming transfer this device
//!   starts (`origin: storage`): no offer; its items are pulled with `storage.get {root, path,
//!   offset}` instead of `files.get`, with the same progress, resume and cancel, and no
//!   `files.done`. `send_files_to` is an ordinary offer with a `target {root, dir}`: the receiver
//!   checks it (storage shared with the sender, a writable root, an existing folder) and writes
//!   through its storage provider, which keeps only each file's name and never replaces a file;
//!   otherwise it declines.

use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::{
    caps::FILES,
    conn::session::Session,
    error::{CoreError, Result},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    streams::{self, Answer},
    time::now_ms,
    types::*,
};

pub const CHUNK: usize = 64 * 1024;
pub const MAX_ITEMS: usize = 10_000;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
/// How long an interrupted transfer waits for the other device to come back.
pub const RESUME_WINDOW: Duration = Duration::from_secs(600);
/// How long an offer waits for an answer.
const OFFER_WINDOW: Duration = Duration::from_secs(1800);
/// Finished transfers kept for `list_transfers`.
const KEEP_FINISHED: usize = 100;
const PARTIAL_DIR: &str = ".axihub-partial";

/// What a `TransferSource` or `TransferWriter` reports when it fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FileAccessError {
    #[error("{reason}")]
    Failed { reason: String },
}

impl FileAccessError {
    pub fn failed(reason: impl std::fmt::Display) -> Self {
        FileAccessError::Failed { reason: reason.to_string() }
    }
}

impl From<std::io::Error> for FileAccessError {
    fn from(e: std::io::Error) -> Self {
        FileAccessError::failed(e)
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for FileAccessError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        FileAccessError::failed(e.reason)
    }
}

/// Reads the items of an outgoing transfer. Android implements it over content URIs (for example
/// with `ParcelFileDescriptor` and a `FileChannel` positioned at `offset`). Called from a
/// background thread; may block.
#[uniffi::export(foreign)]
pub trait TransferSource: Send + Sync {
    /// Up to `max_len` bytes of item `item` from `offset`. Fewer only at the end; empty at the end.
    fn read(&self, item: u32, offset: u64, max_len: u32) -> std::result::Result<Vec<u8>, FileAccessError>;
}

/// Optional companion of a `TransferSource`, given to `send_streams`: tells the shell when the
/// core is done reading an item, so it can close the file descriptor it holds for it instead of
/// keeping all of them open until the whole transfer ends. (A separate trait because UniFFI
/// foreign traits cannot have default methods: adding this method to `TransferSource` would
/// break every existing implementer.)
///
/// Called once for every stream the other device opened for an item, after the last `read` of
/// that stream, from a background thread (it must not block for long): `ok` is true when every
/// byte of the item was sent, false when the stream failed, the connection dropped or the
/// transfer was cancelled. After `ok == false` the item can still be asked for again (an
/// interrupted transfer resumes from where the receiver stopped, and `read` is then called with
/// the new offset), so reopen on demand. Items nobody asked for get no call.
#[uniffi::export(foreign)]
pub trait TransferItemObserver: Send + Sync {
    fn item_finished(&self, transfer_id: String, item: u32, ok: bool);
}

/// Stores the items of an incoming transfer. The built-in `DirTransferWriter` writes into
/// `receive_dir`; Android supplies one that writes to MediaStore Downloads so other apps can open
/// the files. Called from a background thread; may block. Calls for one item never overlap.
#[uniffi::export(foreign)]
pub trait TransferWriter: Send + Sync {
    /// Starts or resumes item `item`. `name` is the sanitised relative path (`/`-separated, no
    /// `..`). Returns how many bytes of it are already stored (the resume offset; 0 for a new
    /// file). A writer that cannot resume returns 0 and starts over.
    fn begin(&self, transfer_id: String, item: u32, name: String, mime: Option<String>, size: u64) -> std::result::Result<u64, FileAccessError>;
    /// Appends bytes.
    fn write(&self, transfer_id: String, item: u32, data: Vec<u8>) -> std::result::Result<(), FileAccessError>;
    /// All bytes are written: make the file visible. Returns where it is (a path or a content
    /// URI), for `Transfer.saved_paths`.
    fn finish(&self, transfer_id: String, item: u32) -> std::result::Result<String, FileAccessError>;
    /// The item stops here. `discard`: delete the partial data (cancelled); otherwise keep it for
    /// a resume.
    fn abort(&self, transfer_id: String, item: u32, discard: bool);
}

// ---------------------------------------------------------------- names

/// Windows device names, refused as file names on Windows whatever the extension.
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
const MAX_COMPONENT: usize = 150;
const MAX_DEPTH: usize = 16;

/// One path component from another device, made safe on Windows, Linux and Android: no
/// separators, control or reserved characters, no `.`/`..`, no trailing dots or spaces, no device
/// names, at most 150 bytes. `None` if nothing is left.
pub fn sanitize_component(c: &str) -> Option<String> {
    let mut s: String = c
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() || s == "." || s == ".." {
        return None;
    }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        s = format!("_{s}");
    }
    if s.len() > MAX_COMPONENT {
        // Keep the extension when it is short.
        let ext = s.rfind('.').map(|i| s[i..].to_string()).filter(|e| e.len() <= 16).unwrap_or_default();
        let mut end = MAX_COMPONENT - ext.len();
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s = format!("{}{ext}", &s[..end]);
    }
    Some(s)
}

/// A relative name from another device (`/` or `\` separated) as safe components joined with
/// `/`. Never empty, never absolute, never climbing out. The partial-data folder name is renamed.
pub fn sanitize_relative(name: &str) -> String {
    let mut parts: Vec<String> = name.split(['/', '\\']).filter_map(sanitize_component).collect();
    if parts.len() > MAX_DEPTH {
        let tail = parts.split_off(parts.len() - MAX_DEPTH);
        parts = tail;
    }
    if let Some(first) = parts.first_mut()
        && first.eq_ignore_ascii_case(PARTIAL_DIR)
    {
        *first = format!("_{}", &first[1..]);
    }
    if parts.is_empty() { "file".to_string() } else { parts.join("/") }
}

/// The path of a sanitised relative name inside `dir`, checked to stay inside it.
pub fn contained_path(dir: &Path, relative: &str) -> anyhow::Result<PathBuf> {
    let mut p = dir.to_path_buf();
    for part in relative.split('/') {
        let comp = Path::new(part).components().collect::<Vec<_>>();
        if comp.len() != 1 || !matches!(comp[0], Component::Normal(_)) {
            bail!("refusing the name '{relative}'");
        }
        p.push(part);
    }
    if !p.starts_with(dir) || p == dir {
        bail!("refusing the name '{relative}'");
    }
    Ok(p)
}

/// `name.ext`, then `name (1).ext`, `name (2).ext`, ... : the first that does not exist.
pub fn numbered(path: &Path, n: u32) -> PathBuf {
    if n == 0 {
        return path.to_path_buf();
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = match path.extension() {
        Some(ext) if !stem.is_empty() => format!("{stem} ({n}).{}", ext.to_string_lossy()),
        _ => format!("{} ({n})", path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
    };
    path.with_file_name(name)
}

/// Creates a new, empty file at `path` or the first numbered name that is free, and returns it.
/// `create_new` makes the choice race-free: an existing file is never touched.
pub fn reserve_unique(path: &Path) -> std::io::Result<PathBuf> {
    for n in 0..10_000 {
        let p = numbered(path, n);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free file name"))
}

/// A MIME type from the extension (for the offer; informational).
pub fn guess_mime(name: &str) -> Option<String> {
    let ext = name.rsplit('.').next()?.to_ascii_lowercase();
    let m = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        "txt" | "log" => "text/plain",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => return None,
    };
    Some(m.to_string())
}

// ---------------------------------------------------------------- the built-in writer

/// An item being written: the partial file, its path and the sanitised final name.
type OpenItem = (File, PathBuf, String);

/// Writes received files into a folder (the desktop default; see the module documentation).
pub struct DirTransferWriter {
    dir: PathBuf,
    open: Mutex<HashMap<(String, u32), OpenItem>>,
}

impl DirTransferWriter {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        DirTransferWriter { dir: dir.into(), open: Mutex::new(HashMap::new()) }
    }

    fn partial(&self, transfer_id: &str, item: u32) -> PathBuf {
        let safe: String = transfer_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect();
        self.dir.join(PARTIAL_DIR).join(format!("{safe}-{item}.part"))
    }

    /// Deletes partial files older than a week (transfers that never resumed).
    pub fn sweep(&self) {
        let Ok(dir) = std::fs::read_dir(self.dir.join(PARTIAL_DIR)) else { return };
        for e in dir.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(7 * 86_400));
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

impl TransferWriter for DirTransferWriter {
    fn begin(&self, transfer_id: String, item: u32, name: String, _mime: Option<String>, size: u64) -> std::result::Result<u64, FileAccessError> {
        let part = self.partial(&transfer_id, item);
        std::fs::create_dir_all(part.parent().expect("has a parent"))?;
        // Not `append`: on Windows an append-only handle cannot truncate.
        #[allow(clippy::suspicious_open_options)]
        let mut f = std::fs::OpenOptions::new().create(true).read(true).write(true).open(&part)?;
        let mut have = f.metadata()?.len();
        if have > size {
            f.set_len(0)?;
            have = 0;
        }
        f.seek(SeekFrom::End(0))?;
        self.open.lock().unwrap().insert((transfer_id, item), (f, part, sanitize_relative(&name)));
        Ok(have)
    }

    fn write(&self, transfer_id: String, item: u32, data: Vec<u8>) -> std::result::Result<(), FileAccessError> {
        let mut open = self.open.lock().unwrap();
        let (f, _, _) = open.get_mut(&(transfer_id, item)).ok_or_else(|| FileAccessError::failed("item not started"))?;
        f.write_all(&data)?;
        Ok(())
    }

    fn finish(&self, transfer_id: String, item: u32) -> std::result::Result<String, FileAccessError> {
        let (f, part, name) =
            self.open.lock().unwrap().remove(&(transfer_id, item)).ok_or_else(|| FileAccessError::failed("item not started"))?;
        f.sync_all()?;
        drop(f);
        let target = contained_path(&self.dir, &name).map_err(FileAccessError::failed)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let path = reserve_unique(&target)?;
        // Replaces only the empty placeholder this call just created.
        if let Err(e) = std::fs::rename(&part, &path) {
            let _ = std::fs::remove_file(&path);
            return Err(e.into());
        }
        Ok(path.display().to_string())
    }

    fn abort(&self, transfer_id: String, item: u32, discard: bool) {
        let entry = self.open.lock().unwrap().remove(&(transfer_id.clone(), item));
        let part = entry.map(|(_, p, _)| p).unwrap_or_else(|| self.partial(&transfer_id, item));
        if discard {
            let _ = std::fs::remove_file(part);
        }
    }
}

// ---------------------------------------------------------------- transfer state

enum Origin {
    Paths(Vec<PathBuf>),
    Stream(Arc<dyn TransferSource>, Option<Arc<dyn TransferItemObserver>>),
}

/// Where the items of a `storage_fetch` are on the serving device.
#[derive(Clone)]
struct Pull {
    root: String,
    /// One path per item.
    paths: Vec<String>,
}

struct Entry {
    t: Transfer,
    peer: EndpointId,
    origin: Option<Origin>,
    writer: Option<Arc<dyn TransferWriter>>,
    /// A copy from another device's storage (`storage_fetch`): pulled with `storage.get`.
    pull: Option<Pull>,
    /// Bytes done per item.
    done: Vec<u64>,
    cancel: Arc<Notify>,
    /// What the last `transfer_changed` for this transfer carried: state, error, number of saved
    /// paths and bytes done. A new event goes out only when the state, error or saved paths
    /// differ from it, or (not for a finished transfer) the bytes done do, at most every
    /// `PROGRESS_INTERVAL`.
    emitted: (TransferState, Option<String>, usize, u64),
    last_emit: Instant,
    last_activity: Instant,
    running: bool,
}

impl Entry {
    fn bytes_done(&self) -> u64 {
        self.done.iter().sum()
    }
}

pub(crate) struct FilesState {
    transfers: Mutex<HashMap<String, Entry>>,
    writer: RwLock<Option<Arc<dyn TransferWriter>>>,
}

impl FilesState {
    pub fn new() -> Self {
        FilesState { transfers: Mutex::new(HashMap::new()), writer: RwLock::new(None) }
    }
}

#[derive(Serialize, Deserialize)]
struct OfferBody {
    transfer: String,
    items: Vec<TransferItem>,
    /// `send_files_to`: the folder of the receiver's storage to write into (0.6.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<OfferTarget>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct OfferTarget {
    root: String,
    dir: String,
}

fn new_id() -> String {
    data_encoding::HEXLOWER.encode(&rand::random::<[u8; 12]>())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Lists the files under `paths`: a file as its name, a folder as its files with relative names.
fn expand(paths: &[String]) -> Result<(Vec<TransferItem>, Vec<PathBuf>)> {
    let mut items = vec![];
    let mut files = vec![];
    fn walk(dir: &Path, prefix: &str, items: &mut Vec<TransferItem>, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = format!("{prefix}/{}", e.file_name().to_string_lossy());
            let meta = std::fs::metadata(e.path())?;
            if meta.is_dir() {
                walk(&e.path(), &name, items, files)?;
            } else if meta.is_file() {
                items.push(TransferItem { mime: guess_mime(&name), name, size: meta.len() });
                files.push(e.path());
            }
            if items.len() > MAX_ITEMS {
                return Err(std::io::Error::other(format!("more than {MAX_ITEMS} files")));
            }
        }
        Ok(())
    }
    for p in paths {
        let path = PathBuf::from(p);
        let meta = std::fs::metadata(&path).map_err(|e| CoreError::invalid(format!("{p}: {e}")))?;
        let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        if meta.is_dir() {
            walk(&path, &base, &mut items, &mut files).map_err(|e| CoreError::invalid(format!("{p}: {e}")))?;
        } else {
            items.push(TransferItem { mime: guess_mime(&base), name: base, size: meta.len() });
            files.push(path);
        }
    }
    if items.is_empty() {
        return Err(CoreError::invalid("nothing to send (empty folders only?)"));
    }
    if items.len() > MAX_ITEMS {
        return Err(CoreError::invalid(format!("at most {MAX_ITEMS} files per transfer")));
    }
    Ok((items, files))
}

impl Inner {
    fn emit_transfer(&self, t: &Transfer) {
        self.ev.emit(HubEvent::TransferChanged(t.clone()));
    }

    /// Changes a transfer under the lock and emits it. Returns the result of `f`.
    fn with_transfer<R>(&self, id: &str, f: impl FnOnce(&mut Entry) -> R) -> Option<R> {
        let (r, t, finished) = {
            let mut all = self.files.transfers.lock().unwrap();
            let e = all.get_mut(id)?;
            let before = e.emitted.0;
            let r = f(e);
            e.t.bytes_done = e.bytes_done().min(e.t.bytes_total);
            // Emit once per real change. Callers also touch a transfer without changing it
            // (clearing `running`, a progress update that arrives after the transfer was
            // cancelled): those must not repeat the last event.
            let (state, error, saved, bytes) = (e.t.state, e.t.error.clone(), e.t.saved_paths.len(), e.t.bytes_done);
            let changed = (state, &error, saved) != (e.emitted.0, &e.emitted.1, e.emitted.2);
            let now = Instant::now();
            let progressed = !state.is_final() && bytes != e.emitted.3 && now.duration_since(e.last_emit) >= PROGRESS_INTERVAL;
            let t = if changed || progressed {
                e.last_emit = now;
                e.emitted = (state, error, saved, bytes);
                Some(e.t.clone())
            } else {
                None
            };
            // Done or failed just now: one activity entry.
            let finished = (state != before && matches!(state, TransferState::Done | TransferState::Failed)).then(|| (e.t.clone(), e.peer));
            (r, t, finished)
        };
        if let Some(t) = t {
            self.emit_transfer(&t);
        }
        if let Some((t, peer)) = finished {
            let kind = match (t.state, t.direction) {
                (TransferState::Failed, _) => "files_failed",
                (_, TransferDirection::Outgoing) => "files_sent",
                (_, TransferDirection::Incoming) => "files_received",
            };
            let detail = [
                ("count", t.items.len().to_string()),
                ("bytes", t.bytes_total.to_string()),
                ("first_name", t.items.first().map(|i| i.name.clone()).unwrap_or_default()),
            ];
            self.record_activity(kind, Some(&peer), &detail);
        }
        Some(r)
    }

    fn insert_transfer(&self, e: Entry) {
        let t = e.t.clone();
        let mut all = self.files.transfers.lock().unwrap();
        // Forget the oldest finished transfers.
        let mut dropped = vec![];
        let mut finished: Vec<(u64, String)> =
            all.values().filter(|x| x.t.state.is_final()).map(|x| (x.t.started_at, x.t.id.clone())).collect();
        if finished.len() >= KEEP_FINISHED {
            finished.sort();
            for (_, id) in finished.iter().take(finished.len() + 1 - KEEP_FINISHED) {
                all.remove(id);
                dropped.push(id.clone());
            }
        }
        all.insert(t.id.clone(), e);
        drop(all);
        if !dropped.is_empty() {
            self.ev.emit(HubEvent::TransfersCleared(TransfersCleared { ids: dropped }));
        }
        self.emit_transfer(&t);
    }

    fn new_entry(&self, t: Transfer, peer: EndpointId) -> Entry {
        let n = t.items.len();
        let emitted = (t.state, t.error.clone(), t.saved_paths.len(), t.bytes_done);
        Entry {
            t,
            peer,
            origin: None,
            writer: None,
            pull: None,
            done: vec![0; n],
            cancel: Arc::new(Notify::new()),
            emitted,
            last_emit: Instant::now(),
            last_activity: Instant::now(),
            running: false,
        }
    }

    // ---------- commands ----------

    pub fn set_transfer_writer(&self, writer: Option<Arc<dyn TransferWriter>>) {
        *self.files.writer.write().unwrap() = writer;
    }

    pub async fn send_files(&self, device_id: &str, paths: &[String]) -> Result<Transfer> {
        let s = self.session_for(device_id, FILES, CapabilityRole::Source)?;
        let (items, files) = expand(paths)?;
        self.start_offer(&s, items, Origin::Paths(files), None).await
    }

    /// Offers files and folders into a folder of the other device's storage. The receiver checks
    /// the folder (its root must be writable) and stores them there under new names.
    pub async fn send_files_to(&self, device_id: &str, paths: &[String], root: &str, dir_path: &str) -> Result<Transfer> {
        crate::browse::check_root(root).map_err(|e| CoreError::invalid(e.to_string()))?;
        crate::browse::check_path(dir_path).map_err(|e| CoreError::invalid(e.to_string()))?;
        self.session_for(device_id, crate::caps::STORAGE, CapabilityRole::Sink)?;
        let s = self.session_for(device_id, FILES, CapabilityRole::Source)?;
        let (items, files) = expand(paths)?;
        // The receiver keeps only each file's own name in that folder.
        let target = OfferTarget { root: root.to_string(), dir: dir_path.to_string() };
        self.start_offer(&s, items, Origin::Paths(files), Some(target)).await
    }

    /// Starts an incoming transfer of files found on the other device's storage
    /// (`storage_fetch`). `dest`: write into that folder; `None`: the usual writer.
    pub(crate) fn start_pull(self: &Arc<Self>, s: &Arc<Session>, root: &str, found: Vec<crate::browse::Found>, dest: Option<PathBuf>) -> Result<Transfer> {
        let items: Vec<TransferItem> = found
            .iter()
            .map(|f| TransferItem { name: sanitize_relative(&f.name), size: f.size, mime: f.mime.clone().or_else(|| guess_mime(&f.name)) })
            .collect();
        let t = Transfer {
            id: new_id(),
            peer: s.peer.to_string(),
            direction: TransferDirection::Incoming,
            bytes_total: items.iter().map(|i| i.size).fold(0u64, u64::saturating_add),
            items,
            bytes_done: 0,
            state: TransferState::Transferring,
            error: None,
            saved_paths: vec![],
            started_at: now_ms(),
            origin: TransferOrigin::Storage,
        };
        let writer: Arc<dyn TransferWriter> = match dest {
            Some(d) => Arc::new(DirTransferWriter::new(d)),
            None => self.files.writer.read().unwrap().clone().unwrap_or_else(|| {
                let dir = PathBuf::from(self.features.lock().unwrap().files().receive_dir);
                Arc::new(DirTransferWriter::new(dir))
            }),
        };
        let mut e = self.new_entry(t.clone(), s.peer);
        e.writer = Some(writer);
        e.pull = Some(Pull { root: root.to_string(), paths: found.into_iter().map(|f| f.path).collect() });
        self.insert_transfer(e);
        self.ev.info(format!("[storage] copying {} file(s), {} bytes, from {} (transfer {})", t.items.len(), t.bytes_total, short(&s.peer), t.id));
        self.spawn_receiver(&t.id);
        Ok(t)
    }

    pub async fn send_streams(
        &self,
        device_id: &str,
        items: Vec<TransferItem>,
        source: Arc<dyn TransferSource>,
        observer: Option<Arc<dyn TransferItemObserver>>,
    ) -> Result<Transfer> {
        let s = self.session_for(device_id, FILES, CapabilityRole::Source)?;
        if items.is_empty() || items.len() > MAX_ITEMS {
            return Err(CoreError::invalid(format!("between 1 and {MAX_ITEMS} items")));
        }
        let items = items
            .into_iter()
            .map(|i| TransferItem { mime: i.mime.or_else(|| guess_mime(&i.name)), name: sanitize_relative(&i.name), size: i.size })
            .collect();
        self.start_offer(&s, items, Origin::Stream(source, observer), None).await
    }

    async fn start_offer(&self, s: &Arc<Session>, items: Vec<TransferItem>, origin: Origin, target: Option<OfferTarget>) -> Result<Transfer> {
        let t = Transfer {
            id: new_id(),
            peer: s.peer.to_string(),
            direction: TransferDirection::Outgoing,
            bytes_total: items.iter().map(|i| i.size).sum(),
            items,
            bytes_done: 0,
            state: TransferState::Offered,
            error: None,
            saved_paths: vec![],
            started_at: now_ms(),
            origin: TransferOrigin::Send,
        };
        let mut e = self.new_entry(t.clone(), s.peer);
        e.origin = Some(origin);
        self.insert_transfer(e);
        let body = serde_json::to_value(OfferBody { transfer: t.id.clone(), items: t.items.clone(), target }).unwrap_or_default();
        if let Err(e) = s.send(msg::FILES_OFFER, body).await {
            self.fail_transfer(&t.id, format!("could not send the offer: {e:#}"));
            return Err(CoreError::Unreachable(format!("{e:#}")));
        }
        self.ev.info(format!(
            "[files] offered {} file(s), {} bytes, to {} (transfer {})",
            t.items.len(),
            t.bytes_total,
            short(&s.peer),
            t.id
        ));
        Ok(t)
    }

    pub async fn accept_transfer(self: &Arc<Self>, id: &str) -> Result<()> {
        let peer = {
            let mut all = self.files.transfers.lock().unwrap();
            let e = all.get_mut(id).ok_or_else(|| CoreError::not_found("no such transfer"))?;
            if e.t.direction != TransferDirection::Incoming || e.t.state != TransferState::Offered {
                return Err(CoreError::invalid("only an offered incoming transfer can be accepted"));
            }
            // An offer into a folder of this device's storage came with its own writer.
            let writer = e.writer.clone().or_else(|| self.files.writer.read().unwrap().clone()).unwrap_or_else(|| {
                let dir = PathBuf::from(self.features.lock().unwrap().files().receive_dir);
                let w = DirTransferWriter::new(dir);
                w.sweep();
                Arc::new(w)
            });
            e.writer = Some(writer);
            e.peer
        };
        self.with_transfer(id, |e| e.t.state = TransferState::Transferring);
        if let Some(s) = self.live_session(&peer) {
            let _ = s.send(msg::FILES_ACCEPT, json!({ "transfer": id })).await;
        }
        self.spawn_receiver(id);
        Ok(())
    }

    pub async fn decline_transfer(&self, id: &str) -> Result<()> {
        let peer = {
            let all = self.files.transfers.lock().unwrap();
            let e = all.get(id).ok_or_else(|| CoreError::not_found("no such transfer"))?;
            if e.t.direction != TransferDirection::Incoming || e.t.state != TransferState::Offered {
                return Err(CoreError::invalid("only an offered incoming transfer can be declined"));
            }
            e.peer
        };
        self.with_transfer(id, |e| e.t.state = TransferState::Declined);
        if let Some(s) = self.live_session(&peer) {
            let _ = s.send(msg::FILES_DECLINE, json!({ "transfer": id })).await;
        }
        Ok(())
    }

    pub async fn cancel_transfer(&self, id: &str) -> Result<()> {
        let peer = {
            let all = self.files.transfers.lock().unwrap();
            let e = all.get(id).ok_or_else(|| CoreError::not_found("no such transfer"))?;
            if e.t.state.is_final() {
                return Ok(());
            }
            e.peer
        };
        self.cancel_local(id, "cancelled on this device");
        if let Some(s) = self.live_session(&peer) {
            let _ = s.send(msg::FILES_CANCEL, json!({ "transfer": id })).await;
        }
        Ok(())
    }

    /// Marks a transfer cancelled, stops its streams and deletes partial data.
    fn cancel_local(&self, id: &str, why: &str) {
        let writer_items = self.with_transfer(id, |e| {
            if e.t.state.is_final() {
                return None;
            }
            e.t.state = TransferState::Cancelled;
            e.t.error = Some(why.to_string());
            e.cancel.notify_waiters();
            e.writer.clone().map(|w| (w, e.t.items.len()))
        });
        if let Some(Some((w, n))) = writer_items {
            let id = id.to_string();
            self.rt.spawn_blocking(move || {
                for i in 0..n {
                    w.abort(id.clone(), i as u32, true);
                }
            });
        }
        self.ev.info(format!("[files] transfer {id} cancelled: {why}"));
    }

    fn fail_transfer(&self, id: &str, why: String) {
        self.ev.info(format!("[files] transfer {id} failed: {why}"));
        self.with_transfer(id, |e| {
            if !e.t.state.is_final() {
                e.t.state = TransferState::Failed;
                e.t.error = Some(why);
                e.cancel.notify_waiters();
            }
        });
    }

    pub fn list_transfers(&self) -> Vec<Transfer> {
        let mut v: Vec<Transfer> = self.files.transfers.lock().unwrap().values().map(|e| e.t.clone()).collect();
        v.sort_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| a.id.cmp(&b.id)));
        v
    }

    /// Forgets finished transfers and tells the shell (`transfers_cleared`, only when there were
    /// any). Returns how many.
    pub fn clear_finished_transfers(&self) -> u32 {
        let ids: Vec<String> = {
            let mut all = self.files.transfers.lock().unwrap();
            let mut ids: Vec<String> = all.iter().filter(|(_, e)| e.t.state.is_final()).map(|(id, _)| id.clone()).collect();
            ids.sort();
            all.retain(|_, e| !e.t.state.is_final());
            ids
        };
        let n = ids.len() as u32;
        if !ids.is_empty() {
            self.ev.emit(HubEvent::TransfersCleared(TransfersCleared { ids }));
        }
        n
    }

    pub fn get_file_settings(&self) -> FileSettings {
        self.features.lock().unwrap().files()
    }

    pub fn update_file_settings(self: &Arc<Self>, patch: &FileSettingsPatch) -> Result<FileSettings> {
        let s = self.features.lock().unwrap().update_files(patch).map_err(CoreError::InvalidArgument)?;
        if patch.receive_dir.is_some() {
            // The built-in storage provider serves the receive folder by default.
            self.storage_settings_changed();
        }
        Ok(s)
    }

    // ---------- control messages ----------

    pub async fn files_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let id = m.str("transfer").to_string();
        // An incoming offer needs this device as sink; answers about this device's offers come
        // from a sink; cancels can come either way.
        match m.ty.as_str() {
            msg::FILES_OFFER => self.on_offer(s, m).await,
            msg::FILES_ACCEPT | msg::FILES_DECLINE | msg::FILES_DONE => {
                let mine = self.owned_by(&id, &s.peer, TransferDirection::Outgoing);
                if !mine {
                    return;
                }
                match m.ty.as_str() {
                    msg::FILES_ACCEPT => {
                        self.ev.info(format!("[files] {tag} accepted transfer {id}"));
                        self.with_transfer(&id, |e| {
                            if e.t.state == TransferState::Offered {
                                e.t.state = TransferState::Transferring;
                            }
                            e.last_activity = Instant::now();
                        });
                    }
                    msg::FILES_DECLINE => {
                        self.ev.info(format!("[files] {tag} declined transfer {id}"));
                        self.with_transfer(&id, |e| {
                            if !e.t.state.is_final() {
                                e.t.state = TransferState::Declined;
                                e.t.error = m.body.get("reason").and_then(Value::as_str).map(str::to_string);
                            }
                        });
                    }
                    _ => {
                        self.ev.info(format!("[files] transfer {id} to {tag} done"));
                        self.with_transfer(&id, |e| {
                            if !e.t.state.is_final() {
                                for (i, item) in e.t.items.iter().enumerate() {
                                    e.done[i] = item.size;
                                }
                                e.t.state = TransferState::Done;
                                e.t.error = None;
                            }
                        });
                    }
                }
            }
            msg::FILES_CANCEL => {
                let ours = self.owned_by(&id, &s.peer, TransferDirection::Outgoing)
                    || self.owned_by(&id, &s.peer, TransferDirection::Incoming);
                if ours {
                    self.cancel_local(&id, "cancelled on the other device");
                }
            }
            other => self.ev.debug(format!("[{tag}] ignoring {other}")),
        }
    }

    fn owned_by(&self, id: &str, peer: &EndpointId, dir: TransferDirection) -> bool {
        self.files.transfers.lock().unwrap().get(id).is_some_and(|e| e.peer == *peer && e.t.direction == dir)
    }

    async fn on_offer(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let offer: OfferBody = match serde_json::from_value(m.body) {
            Ok(o) => o,
            Err(e) => {
                self.ev.debug(format!("[files] bad offer from {tag}: {e}"));
                return;
            }
        };
        let decline = |reason: &str| {
            let (s, id, reason) = (s.clone(), offer.transfer.clone(), reason.to_string());
            async move {
                let _ = s.send(msg::FILES_DECLINE, json!({ "transfer": id, "reason": reason })).await;
            }
        };
        if !self.cap_allowed(&s.peer, FILES, CapabilityRole::Sink) {
            decline("this device does not take files from that device").await;
            return;
        }
        if !valid_id(&offer.transfer) || self.files.transfers.lock().unwrap().contains_key(&offer.transfer) {
            decline("bad transfer id").await;
            return;
        }
        if offer.items.is_empty() || offer.items.len() > MAX_ITEMS {
            decline("bad item list").await;
            return;
        }
        let items: Vec<TransferItem> = offer
            .items
            .iter()
            .map(|i| TransferItem { name: sanitize_relative(&i.name), size: i.size, mime: i.mime.clone().filter(|m| m.len() < 128) })
            .collect();
        // Into a folder of this device's storage (`send_files_to` on the other device).
        let target_writer = match &offer.target {
            None => None,
            Some(t) => match self.storage_target_writer(s, &t.root, &t.dir) {
                Ok(w) => Some(w),
                Err(e) => {
                    decline(&format!("{e:#}")).await;
                    return;
                }
            },
        };
        let t = Transfer {
            id: offer.transfer.clone(),
            peer: s.peer.to_string(),
            direction: TransferDirection::Incoming,
            bytes_total: items.iter().map(|i| i.size).fold(0u64, u64::saturating_add),
            items,
            bytes_done: 0,
            state: TransferState::Offered,
            error: None,
            saved_paths: vec![],
            started_at: now_ms(),
            origin: TransferOrigin::Send,
        };
        self.ev.info(format!("[files] {tag} offers {} file(s), {} bytes (transfer {})", t.items.len(), t.bytes_total, t.id));
        let id = t.id.clone();
        let mut entry = self.new_entry(t, s.peer);
        entry.writer = target_writer;
        self.insert_transfer(entry);
        if self.features.lock().unwrap().files().auto_accept
            && let Err(e) = self.accept_transfer(&id).await
        {
            self.ev.warn(format!("[files] accepting {id} failed: {e}"));
        }
    }

    /// A session became ready: wake receivers waiting to resume.
    pub fn files_on_ready(&self, _s: &Arc<Session>) {
        self.files_wake.notify_waiters();
    }

    // ---------- receiving ----------

    fn spawn_receiver(self: &Arc<Self>, id: &str) {
        let start = self.with_transfer(id, |e| {
            if e.running {
                false
            } else {
                e.running = true;
                true
            }
        });
        if start == Some(true) {
            let (inner, id) = (self.clone(), id.to_string());
            self.rt.spawn(async move {
                inner.receive(&id).await;
                inner.with_transfer(&id, |e| e.running = false);
            });
        }
    }

    async fn receive(self: &Arc<Self>, id: &str) {
        let Some((peer, items, writer, cancel)) =
            self.with_transfer(id, |e| (e.peer, e.t.items.clone(), e.writer.clone(), e.cancel.clone()))
        else {
            return;
        };
        let Some(writer) = writer else { return };
        for (i, item) in items.iter().enumerate() {
            let mut failures = 0u32;
            loop {
                if self.transfer_final(id) {
                    return;
                }
                let Some(s) = self.wait_for_peer(id, &peer, &cancel).await else { return };
                match self.receive_item(id, &s, i as u32, item, &writer, &cancel).await {
                    Ok(path) => {
                        self.with_transfer(id, |e| {
                            e.done[i] = item.size;
                            e.t.saved_paths.push(path);
                            e.t.error = None;
                        });
                        break;
                    }
                    Err(ItemError::Fatal(why)) => {
                        let w = writer.clone();
                        let tid = id.to_string();
                        let _ = tokio::task::spawn_blocking(move || w.abort(tid, i as u32, true)).await;
                        self.fail_transfer(id, why);
                        return;
                    }
                    Err(ItemError::Interrupted(why)) => {
                        if self.transfer_final(id) {
                            return;
                        }
                        failures += 1;
                        let w = writer.clone();
                        let tid = id.to_string();
                        let _ = tokio::task::spawn_blocking(move || w.abort(tid, i as u32, false)).await;
                        let live = self.live_session(&peer).is_some();
                        if live && failures >= 3 {
                            self.fail_transfer(id, why);
                            return;
                        }
                        self.ev.info(format!("[files] transfer {id} interrupted ({why}); it resumes when the device is connected"));
                        // Not over a cancellation that came in meanwhile (a second `cancelled` event).
                        self.with_transfer(id, |e| {
                            if !e.t.state.is_final() {
                                e.t.error = Some(format!("interrupted: {why}; waiting to resume"));
                            }
                        });
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                }
            }
        }
        // A storage copy is not known to the other device: nothing to tell it.
        let pulled = self.files.transfers.lock().unwrap().get(id).is_some_and(|e| e.pull.is_some());
        if !pulled && let Some(s) = self.live_session(&peer) {
            let _ = s.send(msg::FILES_DONE, json!({ "transfer": id })).await;
        }
        self.with_transfer(id, |e| {
            if !e.t.state.is_final() {
                e.t.state = TransferState::Done;
                e.t.error = None;
            }
        });
        self.ev.info(format!("[files] transfer {id} complete"));
    }

    fn transfer_final(&self, id: &str) -> bool {
        self.files.transfers.lock().unwrap().get(id).is_none_or(|e| e.t.state.is_final())
    }

    /// The live session to the sender, waiting up to `RESUME_WINDOW` for it to come back.
    async fn wait_for_peer(&self, id: &str, peer: &EndpointId, cancel: &Notify) -> Option<Arc<Session>> {
        let deadline = Instant::now() + RESUME_WINDOW;
        loop {
            if self.transfer_final(id) {
                return None;
            }
            if let Some(s) = self.live_session(peer) {
                return Some(s);
            }
            if Instant::now() >= deadline {
                self.fail_transfer(id, "interrupted, and the other device did not come back".into());
                return None;
            }
            tokio::select! {
                _ = self.files_wake.notified() => {}
                _ = cancel.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
        }
    }

    async fn receive_item(
        &self,
        id: &str,
        s: &Arc<Session>,
        i: u32,
        item: &TransferItem,
        writer: &Arc<dyn TransferWriter>,
        cancel: &Notify,
    ) -> std::result::Result<String, ItemError> {
        let (w, tid, name, mime, size) = (writer.clone(), id.to_string(), item.name.clone(), item.mime.clone(), item.size);
        let offset = tokio::task::spawn_blocking(move || w.begin(tid, i, name, mime, size))
            .await
            .map_err(|e| ItemError::Fatal(e.to_string()))?
            .map_err(|e| ItemError::Fatal(format!("cannot store '{}': {e}", item.name)))?;
        if offset > 0 {
            self.ev.info(format!("[files] transfer {id}: resuming '{}' at byte {offset}", item.name));
        }
        self.with_transfer(id, |e| e.done[i as usize] = offset);
        let mut got = offset;
        if offset < item.size {
            let pull = self.files.transfers.lock().unwrap().get(id).and_then(|e| e.pull.clone());
            let (ty, body) = match &pull {
                // A copy from the other device's storage: the file by its path there.
                Some(p) => (msg::STORAGE_GET, json!({ "root": p.root, "path": p.paths.get(i as usize), "offset": offset })),
                None => (msg::FILES_GET, json!({ "transfer": id, "item": i, "offset": offset })),
            };
            let mut f = streams::fetch(s, ty, body)
                .await
                .map_err(|e| match e.downcast_ref::<streams::Refused>() {
                    // The sender refused (cancelled, file gone): no point retrying.
                    Some(r) => ItemError::Fatal(r.0.clone()),
                    None => ItemError::Interrupted(format!("{e:#}")),
                })?;
            let mut buf = vec![0u8; CHUNK];
            loop {
                let n = tokio::select! {
                    r = f.recv().read(&mut buf) => r.map_err(|e| ItemError::Interrupted(e.to_string()))?,
                    _ = cancel.notified() => return Err(ItemError::Interrupted("cancelled".into())),
                };
                let Some(n) = n else { break };
                if got + n as u64 > item.size {
                    return Err(ItemError::Fatal("the other device sent more than the file's size".into()));
                }
                let (w, tid, data) = (writer.clone(), id.to_string(), buf[..n].to_vec());
                tokio::task::spawn_blocking(move || w.write(tid, i, data))
                    .await
                    .map_err(|e| ItemError::Fatal(e.to_string()))?
                    .map_err(|e| ItemError::Fatal(format!("writing '{}': {e}", item.name)))?;
                got += n as u64;
                self.with_transfer(id, |e| {
                    e.done[i as usize] = got;
                    e.last_activity = Instant::now();
                });
                if self.transfer_final(id) {
                    return Err(ItemError::Interrupted("the transfer ended".into()));
                }
            }
            if got < item.size {
                return Err(ItemError::Interrupted(format!("the stream ended at {got} of {} bytes", item.size)));
            }
        }
        let (w, tid) = (writer.clone(), id.to_string());
        tokio::task::spawn_blocking(move || w.finish(tid, i))
            .await
            .map_err(|e| ItemError::Fatal(e.to_string()))?
            .map_err(|e| ItemError::Fatal(format!("saving '{}': {e}", item.name)))
    }

    // ---------- sending ----------

    pub async fn serve_file(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        let id = req.str("transfer").to_string();
        let i = req.body.get("item").and_then(Value::as_u64).context("no item")? as usize;
        let offset = req.body.get("offset").and_then(Value::as_u64).unwrap_or(0);
        if !self.cap_allowed(&s.peer, FILES, CapabilityRole::Source) {
            bail!("files are not shared with this device");
        }
        // The request may overtake files.accept on the control stream: it counts as acceptance.
        let (origin, size, cancel) = {
            let mut all = self.files.transfers.lock().unwrap();
            let e = all.get_mut(&id).context("no such transfer")?;
            if e.peer != s.peer || e.t.direction != TransferDirection::Outgoing {
                bail!("no such transfer");
            }
            match e.t.state {
                TransferState::Offered => e.t.state = TransferState::Transferring,
                TransferState::Transferring => {}
                other => bail!("the transfer is {other:?}"),
            }
            let item = e.t.items.get(i).context("no such item")?;
            if offset > item.size {
                bail!("offset beyond the end");
            }
            e.last_activity = Instant::now();
            let origin = match e.origin.as_ref().context("nothing to send")? {
                Origin::Paths(p) => Origin::Paths(vec![p.get(i).cloned().context("no such item")?]),
                Origin::Stream(src, obs) => Origin::Stream(src.clone(), obs.clone()),
            };
            (origin, item.size, e.cancel.clone())
        };
        self.with_transfer(&id, |e| e.done[i] = offset);
        a.ok(json!({ "size": size })).await?;
        let file = match &origin {
            Origin::Paths(p) => {
                let mut f = File::open(&p[0]).with_context(|| format!("opening {}", p[0].display()))?;
                f.seek(SeekFrom::Start(offset))?;
                Some(f)
            }
            Origin::Stream(..) => None,
        };
        let outcome = self.send_item(&id, i, &origin, file, offset, size, &cancel, a).await;
        // Tell the shell it can release the item (see `TransferItemObserver`).
        if let Origin::Stream(_, Some(obs)) = &origin {
            let (obs, id, ok) = (obs.clone(), id.clone(), outcome.is_ok());
            let _ = tokio::task::spawn_blocking(move || obs.item_finished(id, i as u32, ok)).await;
        }
        outcome
    }

    /// Writes bytes `offset..size` of item `i` to the data stream.
    #[allow(clippy::too_many_arguments)]
    async fn send_item(
        &self,
        id: &str,
        i: usize,
        origin: &Origin,
        mut file: Option<File>,
        offset: u64,
        size: u64,
        cancel: &Notify,
        a: &mut Answer,
    ) -> anyhow::Result<()> {
        let mut pos = offset;
        while pos < size {
            let want = CHUNK.min((size - pos) as usize);
            let chunk = match (origin, file.as_mut()) {
                (Origin::Paths(_), Some(f)) => {
                    let mut buf = vec![0u8; want];
                    let n = f.read(&mut buf)?;
                    buf.truncate(n);
                    buf
                }
                (Origin::Stream(src, _), _) => {
                    let (src, item, at) = (src.clone(), i as u32, pos);
                    tokio::task::spawn_blocking(move || src.read(item, at, want as u32)).await??
                }
                _ => bail!("nothing to send"),
            };
            if chunk.is_empty() {
                bail!("the file is shorter than offered");
            }
            let chunk = &chunk[..chunk.len().min((size - pos) as usize)];
            tokio::select! {
                r = a.write(chunk) => r?,
                _ = cancel.notified() => bail!("cancelled"),
            }
            pos += chunk.len() as u64;
            self.with_transfer(id, |e| {
                e.done[i] = pos;
                e.last_activity = Instant::now();
            });
            if self.transfer_final(id) {
                bail!("the transfer ended");
            }
        }
        Ok(())
    }

    /// Fails transfers that waited too long: an offer nobody answered, a transfer whose other
    /// device did not come back.
    pub async fn run_transfer_sweeper(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let stale: Vec<(String, &'static str)> = {
                let all = self.files.transfers.lock().unwrap();
                all.values()
                    .filter_map(|e| {
                        let idle = e.last_activity.elapsed();
                        match (e.t.state, e.t.direction) {
                            (TransferState::Offered, _) if idle > OFFER_WINDOW => Some((e.t.id.clone(), "the offer was not answered")),
                            (TransferState::Transferring, TransferDirection::Outgoing) if idle > RESUME_WINDOW => {
                                Some((e.t.id.clone(), "interrupted, and the other device did not come back"))
                            }
                            _ => None,
                        }
                    })
                    .collect()
            };
            for (id, why) in stale {
                self.fail_transfer(&id, why.into());
            }
        }
    }
}

enum ItemError {
    /// Retry from the bytes already stored, once the device is connected.
    Interrupted(String),
    /// Give up the transfer.
    Fatal(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sanitised() {
        assert_eq!(sanitize_relative("photo.jpg"), "photo.jpg");
        assert_eq!(sanitize_relative("../../etc/passwd"), "etc/passwd");
        assert_eq!(sanitize_relative("..\\..\\Windows\\System32\\x.dll"), "Windows/System32/x.dll");
        assert_eq!(sanitize_relative("/abs/path.txt"), "abs/path.txt");
        assert_eq!(sanitize_relative("C:\\Users\\x.txt"), "C/Users/x.txt");
        assert_eq!(sanitize_relative("a/./b/../c"), "a/b/c");
        assert_eq!(sanitize_relative("CON"), "_CON");
        assert_eq!(sanitize_relative("dir/nul.txt"), "dir/_nul.txt");
        assert_eq!(sanitize_relative("con.d/file"), "_con.d/file");
        assert_eq!(sanitize_relative("trailing. . "), "trailing");
        assert_eq!(sanitize_relative("a\u{0}b\nc|d?e*f<g>h\"i:j"), "abcdefghij");
        assert_eq!(sanitize_relative("file.txt:stream"), "file.txtstream", "no alternate data streams");
        assert_eq!(sanitize_relative(""), "file");
        assert_eq!(sanitize_relative("../.."), "file");
        assert_eq!(sanitize_relative(".axihub-partial/x"), "_axihub-partial/x");
        assert_eq!(sanitize_relative(".bashrc"), ".bashrc", "hidden files are allowed");
        assert_eq!(sanitize_relative("عمر/صورة.jpg"), "عمر/صورة.jpg");
        let long = format!("{}.jpeg", "x".repeat(400));
        let s = sanitize_relative(&long);
        assert!(s.len() <= MAX_COMPONENT && s.ends_with(".jpeg"));
        let long_arabic = "ع".repeat(200);
        assert!(sanitize_relative(&long_arabic).len() <= MAX_COMPONENT);
        let deep = (0..40).map(|i| i.to_string()).collect::<Vec<_>>().join("/");
        assert_eq!(sanitize_relative(&deep).split('/').count(), MAX_DEPTH);
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        let dir = PathBuf::from(if cfg!(windows) { "C:\\rx" } else { "/rx" });
        assert_eq!(contained_path(&dir, "a/b.txt").unwrap(), dir.join("a").join("b.txt"));
        for bad in ["..", "a/../../b", "/etc", "a//b", "", "C:", "."] {
            assert!(contained_path(&dir, bad).is_err(), "{bad:?} is refused");
        }
        // Everything sanitize_relative produces is accepted.
        for name in ["../../x", "C:\\a\\b", "CON", "", "a/./b"] {
            assert!(contained_path(&dir, &sanitize_relative(name)).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn received_files_never_overwrite() {
        let dir = crate::storage::test_dir("files-unique");
        let p = dir.join("photo.jpg");
        std::fs::write(&p, b"existing").unwrap();
        let r1 = reserve_unique(&p).unwrap();
        assert_eq!(r1, dir.join("photo (1).jpg"));
        let r2 = reserve_unique(&p).unwrap();
        assert_eq!(r2, dir.join("photo (2).jpg"));
        assert_eq!(std::fs::read(&p).unwrap(), b"existing");
        assert_eq!(numbered(&dir.join("README"), 3), dir.join("README (3)"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_dir_writer_resumes_and_finishes_inside_its_folder() {
        let dir = crate::storage::test_dir("files-writer");
        let w = DirTransferWriter::new(&dir);
        let id = "t1".to_string();
        assert_eq!(w.begin(id.clone(), 0, "sub/../../evil.txt".into(), None, 10).unwrap(), 0);
        w.write(id.clone(), 0, b"hello".to_vec()).unwrap();
        w.abort(id.clone(), 0, false); // interrupted: keep the partial data
        assert_eq!(w.begin(id.clone(), 0, "sub/../../evil.txt".into(), None, 10).unwrap(), 5, "resume offset");
        w.write(id.clone(), 0, b"world".to_vec()).unwrap();
        let path = PathBuf::from(w.finish(id.clone(), 0).unwrap());
        assert!(path.starts_with(&dir), "stays inside the receive folder: {}", path.display());
        assert_eq!(path, dir.join("sub").join("evil.txt"));
        assert_eq!(std::fs::read(&path).unwrap(), b"helloworld");
        // Same name again: numbered, the first is untouched.
        assert_eq!(w.begin(id.clone(), 1, "sub/evil.txt".into(), None, 1).unwrap(), 0);
        w.write(id.clone(), 1, b"x".to_vec()).unwrap();
        let second = PathBuf::from(w.finish(id.clone(), 1).unwrap());
        assert_eq!(second, dir.join("sub").join("evil (1).txt"));
        assert_eq!(std::fs::read(&path).unwrap(), b"helloworld");
        // A partial file larger than the item (a different file under the same id) restarts.
        assert_eq!(w.begin("t2".into(), 0, "a".into(), None, 100).unwrap(), 0);
        w.write("t2".into(), 0, vec![1; 50]).unwrap();
        w.abort("t2".into(), 0, false);
        assert_eq!(w.begin("t2".into(), 0, "a".into(), None, 10).unwrap(), 0);
        // Cancel deletes the partial data.
        w.abort("t2".into(), 0, true);
        assert!(!w.partial("t2", 0).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn folders_expand_with_their_structure() {
        let dir = crate::storage::test_dir("files-expand");
        let root = dir.join("album");
        std::fs::create_dir_all(root.join("day 1")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("cover.png"), b"1").unwrap();
        std::fs::write(root.join("day 1").join("a.jpg"), b"22").unwrap();
        let single = dir.join("notes.txt");
        std::fs::write(&single, b"333").unwrap();
        let (items, files) = expand(&[root.display().to_string(), single.display().to_string()]).unwrap();
        let names: Vec<_> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["album/cover.png", "album/day 1/a.jpg", "notes.txt"]);
        assert_eq!(items.iter().map(|i| i.size).sum::<u64>(), 6);
        assert_eq!(items[0].mime.as_deref(), Some("image/png"));
        assert_eq!(files.len(), 3);
        assert!(expand(&[root.join("empty").display().to_string()]).is_err());
        assert!(expand(&[dir.join("missing").display().to_string()]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn transfer_ids() {
        assert!(valid_id(&new_id()));
        assert!(!valid_id("../x"));
        assert!(!valid_id(""));
    }
}
