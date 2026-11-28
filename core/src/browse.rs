//! The `storage` capability: browsing another device's folders and copying from and to them.
//!
//! - **Serving.** A `StorageProvider` answers for this device: on Android the shell's (over shared
//!   storage), on desktops the built-in `DirStorageProvider` over `StorageSettings.shared_folders`
//!   (by default the receive folder). The capability is announced as source only while a provider
//!   has at least one root; the hello is sent again when that changes.
//! - **Browsing** travels on data streams the sink opens: `storage.roots`, `storage.list`,
//!   `storage.thumb`, `storage.get` (a file's bytes from an offset), `storage.expand` (the files
//!   under the chosen paths, for `storage_fetch`). `storage_fetch` is an incoming transfer this
//!   device starts (`Transfer.origin = storage`), pulled with `storage.get` through the ordinary
//!   transfer machinery (progress, resume, cancel). `send_files_to` is an ordinary offer that
//!   names a folder of the other device (`files.offer` with `target`).
//! - **Read and copy only.** Nothing on the serving device is deleted, renamed or moved.
//! - **Paths** are checked twice on the serving side. The core refuses any path that is not plain
//!   relative syntax (`check_path`: no `..`, `.`, empty parts, absolute paths, drive letters,
//!   backslashes, `:` (alternate data streams), control characters, trailing dots or spaces,
//!   Windows device names) before a provider sees it. The built-in provider then resolves the
//!   path and checks it after canonicalisation (`resolve`), so a link or junction that points out
//!   of a shared folder is neither listed nor followed. A shell's provider must apply its own
//!   containment the same way.
//! - **Bounds.** A listing page has at most 500 entries and a folder is read up to
//!   `MAX_DIR_ENTRIES`; thumbnails are made from PNG and JPEG files of at most `MAX_THUMB_SOURCE`
//!   bytes, decoded with size and memory limits (no decompression bombs), and answered with at
//!   most `MAX_THUMB` bytes; an expansion holds at most 10 000 files, 16 folders deep.

use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    caps::STORAGE,
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    files::{FileAccessError, MAX_ITEMS, guess_mime, sanitize_component},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    streams::{self, Answer, Refused},
    types::*,
};

/// A listing page holds at most this many entries; 0 asks for `DEFAULT_PAGE`.
pub const MAX_PAGE: u32 = 500;
pub const DEFAULT_PAGE: u32 = 200;
/// The built-in provider reads at most this many entries of one folder.
pub const MAX_DIR_ENTRIES: usize = 20_000;
/// Thumbnails are made only from pictures up to this size.
pub const MAX_THUMB_SOURCE: u64 = 40 * 1024 * 1024;
/// A thumbnail answer is at most this large.
pub const MAX_THUMB: usize = 1024 * 1024;
/// `storage_open` refuses larger files.
pub const MAX_OPEN: u64 = 256 * 1024 * 1024;
/// The sink's thumbnail cache is trimmed to this size.
pub const THUMB_CACHE: u64 = 200 * 1024 * 1024;
const MAX_PATH: usize = 4096;
const MAX_DEPTH: usize = 64;
const MAX_EXPAND_DEPTH: usize = 16;
const CHUNK: u32 = 64 * 1024;
const PARTIAL_DIR: &str = ".axihub-partial";
/// Windows device names, refused as path components whatever the extension.
const DEVICE_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "CONIN$", "CONOUT$",
];

/// What a device serves. Android implements it over shared storage; `DirStorageProvider` serves
/// folders of a desktop. Called from background threads; may block. Paths are relative to a
/// root, `/`-separated, without a leading slash, and have passed `check_path`; the provider still
/// keeps every access inside the root (resolving links) and leaves out what must not be served.
#[uniffi::export(foreign)]
pub trait StorageProvider: Send + Sync {
    /// The roots served now.
    fn roots(&self) -> Vec<StorageRoot>;
    /// One page of a folder: folders first, then by `sort`. `cursor` continues a listing (the
    /// provider's own token, from `StorageListing.next`).
    fn list(
        &self,
        root: String,
        path: String,
        cursor: Option<String>,
        limit: u32,
        sort: StorageSort,
        descending: bool,
    ) -> std::result::Result<StorageListing, FileAccessError>;
    /// One entry (a file or folder).
    fn stat(&self, root: String, path: String) -> std::result::Result<StorageEntry, FileAccessError>;
    /// Up to `max_len` bytes of a file from `offset`; fewer only at the end.
    fn read(&self, root: String, path: String, offset: u64, max_len: u32) -> std::result::Result<Vec<u8>, FileAccessError>;
    /// A JPEG or PNG at most `max_px` on its longer side, or `None` when there is none.
    fn thumbnail(&self, root: String, path: String, max_px: u32) -> std::result::Result<Option<Vec<u8>>, FileAccessError>;
    /// Starts a new file `name` (a sanitised single name) in folder `dir_path` of a writable root,
    /// never replacing an existing file. Returns a handle for `write`, `finish` and `abort`.
    fn create(&self, root: String, dir_path: String, name: String, mime: Option<String>, size: u64) -> std::result::Result<String, FileAccessError>;
    fn write(&self, handle: String, data: Vec<u8>) -> std::result::Result<(), FileAccessError>;
    /// All bytes are written. Returns where the file is (a path or a content URI).
    fn finish(&self, handle: String) -> std::result::Result<String, FileAccessError>;
    /// The file stops here and is deleted.
    fn abort(&self, handle: String);
}

/// Checks a relative path from another device: plain `/`-separated names only (see the module
/// documentation). `""` is the root. Returns the components.
pub fn check_path(path: &str) -> anyhow::Result<Vec<&str>> {
    if path.is_empty() {
        return Ok(vec![]);
    }
    if path.len() > MAX_PATH {
        bail!("the path is too long");
    }
    if path.contains(['\\', ':', '\0']) || path.chars().any(char::is_control) {
        bail!("refusing the path: it must be plain names separated by '/'");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_DEPTH {
        bail!("the path is too deep");
    }
    for p in &parts {
        check_component(p)?;
    }
    Ok(parts)
}

/// One name in a path: not empty, `.` or `..`, no trailing dot or space, not a device name, at
/// most 255 bytes, none of the characters Windows refuses.
pub fn check_component(p: &str) -> anyhow::Result<()> {
    if p.is_empty() || p == "." || p == ".." {
        bail!("refusing the path: empty, '.' or '..' part");
    }
    if p.len() > 255 || p.ends_with(['.', ' ']) || p.contains(['<', '>', '"', '|', '?', '*', '/', '\\', ':']) {
        bail!("refusing the name '{p}'");
    }
    let stem = p.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if DEVICE_NAMES.contains(&stem.as_str()) {
        bail!("refusing the device name '{p}'");
    }
    Ok(())
}

/// A root ID: 1 to 64 of `[A-Za-z0-9_-.]`.
pub fn check_root(root: &str) -> anyhow::Result<()> {
    if root.is_empty() || root.len() > 64 || !root.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
        bail!("bad root id");
    }
    Ok(())
}

/// The path of `rel` inside the folder `base` (already canonical), resolved and checked to stay
/// inside it after canonicalisation. The target must exist.
pub fn resolve(base: &Path, rel: &str) -> anyhow::Result<PathBuf> {
    let parts = check_path(rel)?;
    let mut p = base.to_path_buf();
    for part in parts {
        p.push(part);
    }
    let real = std::fs::canonicalize(&p).with_context(|| format!("'{rel}' does not exist"))?;
    if !real.starts_with(base) {
        bail!("'{rel}' is outside the shared folder");
    }
    Ok(real)
}

fn millis(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn thumbnailable(name: &str, size: u64) -> bool {
    let lower = name.to_ascii_lowercase();
    size > 0 && size <= MAX_THUMB_SOURCE && (lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg"))
}

/// Folders first, then by `sort` (names ignoring case), then by name for a stable order.
pub fn sort_entries(entries: &mut [StorageEntry], sort: StorageSort, descending: bool) {
    entries.sort_by(|a, b| {
        let key = match sort {
            StorageSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            StorageSort::Modified => a.modified.cmp(&b.modified),
            StorageSort::Size => a.size.cmp(&b.size),
        };
        let key = if descending { key.reverse() } else { key };
        b.dir.cmp(&a.dir).then(key).then_with(|| a.name.cmp(&b.name))
    });
}

/// Makes a thumbnail of a PNG or JPEG file with bounded decoding. Not on Android, whose provider
/// makes its own.
#[cfg(not(target_os = "android"))]
pub fn make_thumbnail(path: &Path, max_px: u32) -> anyhow::Result<Option<Vec<u8>>> {
    use image::{ImageReader, Limits, codecs::jpeg::JpegEncoder};
    let size = std::fs::metadata(path)?.len();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !thumbnailable(&name, size) {
        return Ok(None);
    }
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().context("decoding the picture")?;
    let max_px = max_px.clamp(16, 1024);
    let thumb = img.thumbnail(max_px, max_px).to_rgb8();
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 80).encode_image(&thumb)?;
    if out.len() > MAX_THUMB {
        return Ok(None);
    }
    Ok(Some(out))
}

#[cfg(target_os = "android")]
pub fn make_thumbnail(_path: &Path, _max_px: u32) -> anyhow::Result<Option<Vec<u8>>> {
    Ok(None)
}

/// A file being written by `DirStorageProvider::create`.
struct Upload {
    file: std::fs::File,
    part: PathBuf,
    target: PathBuf,
}

/// The built-in provider: serves folders of this device (`StorageSettings.shared_folders`).
pub struct DirStorageProvider {
    /// Root ID, its folder (canonical), name, writable.
    folders: Vec<(SharedFolder, PathBuf)>,
    uploads: Mutex<HashMap<String, Upload>>,
}

impl DirStorageProvider {
    /// Folders that do not exist (yet) are left out.
    pub fn new(folders: &[SharedFolder]) -> Self {
        let folders = folders.iter().filter_map(|f| std::fs::canonicalize(&f.path).ok().filter(|p| p.is_dir()).map(|p| (f.clone(), p))).collect();
        DirStorageProvider { folders, uploads: Mutex::new(HashMap::new()) }
    }

    fn base(&self, root: &str) -> std::result::Result<&(SharedFolder, PathBuf), FileAccessError> {
        self.folders.iter().find(|(f, _)| f.id == root).ok_or_else(|| FileAccessError::failed("no such root"))
    }

    fn entry(parent: &str, name: &str, real: &Path) -> Option<StorageEntry> {
        check_component(name).ok()?;
        let meta = std::fs::metadata(real).ok()?;
        let dir = meta.is_dir();
        let size = if dir { 0 } else { meta.len() };
        Some(StorageEntry {
            name: name.to_string(),
            path: if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") },
            dir,
            size,
            modified: millis(meta.modified()),
            mime: if dir { None } else { guess_mime(name) },
            thumbnail: !dir && thumbnailable(name, size),
            duration_ms: None,
        })
    }
}

impl StorageProvider for DirStorageProvider {
    fn roots(&self) -> Vec<StorageRoot> {
        self.folders
            .iter()
            .map(|(f, _)| StorageRoot { id: f.id.clone(), name: f.name.clone(), kind: StorageRootKind::Folder, total: None, free: None, writable: f.writable })
            .collect()
    }

    fn list(&self, root: String, path: String, cursor: Option<String>, limit: u32, sort: StorageSort, descending: bool) -> std::result::Result<StorageListing, FileAccessError> {
        let (_, base) = self.base(&root)?;
        let dir = resolve(base, &path).map_err(FileAccessError::failed)?;
        let mut entries = vec![];
        for e in std::fs::read_dir(&dir)?.flatten().take(MAX_DIR_ENTRIES) {
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_empty() && name == PARTIAL_DIR {
                continue;
            }
            // Links and junctions are followed only when they stay inside the folder.
            let Ok(real) = std::fs::canonicalize(e.path()) else { continue };
            if !real.starts_with(base) {
                continue;
            }
            if let Some(entry) = Self::entry(&path, &name, &real) {
                entries.push(entry);
            }
        }
        sort_entries(&mut entries, sort, descending);
        let start: usize = cursor.as_deref().and_then(|c| c.parse().ok()).unwrap_or(0);
        let limit = limit.clamp(1, MAX_PAGE) as usize;
        let page: Vec<StorageEntry> = entries.iter().skip(start).take(limit).cloned().collect();
        let next = (start + page.len() < entries.len()).then(|| (start + page.len()).to_string());
        Ok(StorageListing { root, path, entries: page, next })
    }

    fn stat(&self, root: String, path: String) -> std::result::Result<StorageEntry, FileAccessError> {
        let (f, base) = self.base(&root)?;
        let real = resolve(base, &path).map_err(FileAccessError::failed)?;
        let (parent, name) = match path.rsplit_once('/') {
            Some((p, n)) => (p.to_string(), n.to_string()),
            None if path.is_empty() => (String::new(), f.name.clone()),
            None => (String::new(), path.clone()),
        };
        let meta = std::fs::metadata(&real)?;
        if path.is_empty() {
            return Ok(StorageEntry { name, path, dir: true, size: 0, modified: millis(meta.modified()), mime: None, thumbnail: false, duration_ms: None });
        }
        Self::entry(&parent, &name, &real).ok_or_else(|| FileAccessError::failed("not available"))
    }

    fn read(&self, root: String, path: String, offset: u64, max_len: u32) -> std::result::Result<Vec<u8>, FileAccessError> {
        let (_, base) = self.base(&root)?;
        let real = resolve(base, &path).map_err(FileAccessError::failed)?;
        let mut f = std::fs::File::open(&real)?;
        if !f.metadata()?.is_file() {
            return Err(FileAccessError::failed("not a file"));
        }
        f.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; max_len.min(4 * 1024 * 1024) as usize];
        let mut n = 0;
        while n < buf.len() {
            let got = f.read(&mut buf[n..])?;
            if got == 0 {
                break;
            }
            n += got;
        }
        buf.truncate(n);
        Ok(buf)
    }

    fn thumbnail(&self, root: String, path: String, max_px: u32) -> std::result::Result<Option<Vec<u8>>, FileAccessError> {
        let (_, base) = self.base(&root)?;
        let real = resolve(base, &path).map_err(FileAccessError::failed)?;
        make_thumbnail(&real, max_px).map_err(FileAccessError::failed)
    }

    fn create(&self, root: String, dir_path: String, name: String, _mime: Option<String>, _size: u64) -> std::result::Result<String, FileAccessError> {
        let (f, base) = self.base(&root)?;
        if !f.writable {
            return Err(FileAccessError::failed("that folder is read-only"));
        }
        let dir = resolve(base, &dir_path).map_err(FileAccessError::failed)?;
        if !dir.is_dir() {
            return Err(FileAccessError::failed("not a folder"));
        }
        let name = sanitize_component(&name).ok_or_else(|| FileAccessError::failed("bad name"))?;
        check_component(&name).map_err(FileAccessError::failed)?;
        // Reserve the final name now (never replacing a file), write next to it, rename at the end.
        let target = crate::files::reserve_unique(&dir.join(&name))?;
        let handle = data_encoding::HEXLOWER.encode(&rand::random::<[u8; 12]>());
        let part = dir.join(format!(".{handle}.axihub-part"));
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
        self.uploads.lock().unwrap().insert(handle.clone(), Upload { file, part, target });
        Ok(handle)
    }

    fn write(&self, handle: String, data: Vec<u8>) -> std::result::Result<(), FileAccessError> {
        use std::io::Write;
        let mut up = self.uploads.lock().unwrap();
        let u = up.get_mut(&handle).ok_or_else(|| FileAccessError::failed("unknown upload"))?;
        u.file.write_all(&data)?;
        Ok(())
    }

    fn finish(&self, handle: String) -> std::result::Result<String, FileAccessError> {
        let u = self.uploads.lock().unwrap().remove(&handle).ok_or_else(|| FileAccessError::failed("unknown upload"))?;
        u.file.sync_all()?;
        drop(u.file);
        // Replaces only the empty placeholder `create` reserved.
        std::fs::rename(&u.part, &u.target)?;
        Ok(u.target.display().to_string())
    }

    fn abort(&self, handle: String) {
        if let Some(u) = self.uploads.lock().unwrap().remove(&handle) {
            drop(u.file);
            let _ = std::fs::remove_file(&u.part);
            let _ = std::fs::remove_file(&u.target);
        }
    }
}

/// Which provider answers: the shell's, the built-in one (desktops), or none.
pub(crate) enum ProviderChoice {
    Builtin,
    Shell(Arc<dyn StorageProvider>),
    None,
}

/// A listed entry on another device: device, root and path.
type EntryKey = (String, String, String);

/// A file found by `storage.expand`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// The path on the serving device (for `storage.get`).
    pub path: String,
    /// The name in the transfer: relative to the chosen item's folder.
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub mime: Option<String>,
}

pub(crate) struct BrowseState {
    pub choice: RwLock<ProviderChoice>,
    /// The built-in provider for the current settings (rebuilt when they change).
    builtin: RwLock<Option<Arc<DirStorageProvider>>>,
    /// As a sink: size and modified time of entries listed, for the thumbnail cache key.
    seen: Mutex<HashMap<EntryKey, (u64, u64)>>,
    pub thumbs_dir: PathBuf,
    pub open_dir: PathBuf,
}

impl BrowseState {
    pub fn new(data_dir: &Path) -> Self {
        let open_dir = data_dir.join("open");
        // Quick-look copies serve the current run only.
        let _ = std::fs::remove_dir_all(&open_dir);
        BrowseState {
            choice: RwLock::new(if cfg!(target_os = "android") { ProviderChoice::None } else { ProviderChoice::Builtin }),
            builtin: RwLock::new(None),
            seen: Mutex::new(HashMap::new()),
            thumbs_dir: data_dir.join("thumbs"),
            open_dir,
        }
    }
}

/// Keeps the newest files of a folder within `cap` bytes.
fn trim_dir(dir: &Path, cap: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> =
        rd.flatten().filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))).collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= cap {
        return;
    }
    files.sort();
    for (_, len, p) in files {
        if total <= cap {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

fn refused(e: anyhow::Error) -> CoreError {
    match e.downcast_ref::<Refused>() {
        Some(r) => CoreError::Failed(r.0.clone()),
        None => CoreError::Unreachable(format!("{e:#}")),
    }
}

fn fa(e: FileAccessError) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

impl Inner {
    /// The provider that answers now, if any.
    pub fn storage_provider(&self) -> Option<Arc<dyn StorageProvider>> {
        match &*self.browse.choice.read().unwrap() {
            ProviderChoice::Shell(p) => Some(p.clone()),
            ProviderChoice::None => None,
            ProviderChoice::Builtin => {
                if let Some(p) = self.browse.builtin.read().unwrap().clone() {
                    return Some(p as Arc<dyn StorageProvider>);
                }
                let p = Arc::new(DirStorageProvider::new(&self.features.lock().unwrap().storage().shared_folders));
                *self.browse.builtin.write().unwrap() = Some(p.clone());
                Some(p)
            }
        }
    }

    /// Whether this device serves storage now (a provider with at least one root).
    pub fn storage_available(&self) -> bool {
        self.storage_provider().is_some_and(|p| !p.roots().is_empty())
    }

    // ---------- serving-side commands ----------

    /// Android: the shell's provider, or `None` (no storage served; desktops: the built-in one).
    pub fn set_storage_provider(self: &Arc<Self>, provider: Option<Arc<dyn StorageProvider>>) {
        *self.browse.choice.write().unwrap() = match provider {
            Some(p) => ProviderChoice::Shell(p),
            None if cfg!(target_os = "android") => ProviderChoice::None,
            None => ProviderChoice::Builtin,
        };
        self.refresh_own_caps();
    }

    pub fn get_storage_settings(&self) -> StorageSettings {
        self.features.lock().unwrap().storage()
    }

    pub fn update_storage_settings(self: &Arc<Self>, patch: &StorageSettingsPatch) -> Result<StorageSettings> {
        let s = self.features.lock().unwrap().update_storage(patch).map_err(CoreError::InvalidArgument)?;
        self.storage_settings_changed();
        Ok(s)
    }

    /// The shared folders (or the receive folder they default to) changed: the built-in provider
    /// is made again, and what this device offers follows.
    pub fn storage_settings_changed(self: &Arc<Self>) {
        *self.browse.builtin.write().unwrap() = None;
        self.refresh_own_caps();
    }

    // ---------- browsing-side commands ----------

    fn storage_session(&self, device_id: &str) -> Result<Arc<Session>> {
        self.session_for(device_id, STORAGE, CapabilityRole::Sink)
    }

    pub async fn storage_roots(&self, device_id: &str) -> Result<Vec<StorageRoot>> {
        let s = self.storage_session(device_id)?;
        let f = streams::fetch(&s, msg::STORAGE_ROOTS, json!({})).await.map_err(refused)?;
        serde_json::from_value(f.head.get("roots").cloned().unwrap_or_default()).map_err(|e| CoreError::Failed(format!("bad answer: {e}")))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn storage_list(
        &self,
        device_id: &str,
        root: &str,
        path: &str,
        cursor: Option<&str>,
        limit: u32,
        sort: StorageSort,
        descending: bool,
    ) -> Result<StorageListing> {
        check_root(root).map_err(|e| CoreError::invalid(e.to_string()))?;
        check_path(path).map_err(|e| CoreError::invalid(e.to_string()))?;
        let s = self.storage_session(device_id)?;
        let limit = if limit == 0 { DEFAULT_PAGE } else { limit.min(MAX_PAGE) };
        let body = json!({ "root": root, "path": path, "cursor": cursor, "limit": limit, "sort": sort, "descending": descending });
        let f = streams::fetch(&s, msg::STORAGE_LIST, body).await.map_err(refused)?;
        let listing: StorageListing =
            serde_json::from_value(f.head.get("listing").cloned().unwrap_or_default()).map_err(|e| CoreError::Failed(format!("bad answer: {e}")))?;
        let dev = s.peer.to_string();
        let mut seen = self.browse.seen.lock().unwrap();
        if seen.len() > 50_000 {
            seen.clear();
        }
        for e in listing.entries.iter().filter(|e| !e.dir) {
            seen.insert((dev.clone(), root.to_string(), e.path.clone()), (e.size, e.modified));
        }
        Ok(listing)
    }

    /// Path of a cached thumbnail (fetched now if it is not cached), or `None` when there is none.
    pub async fn storage_thumbnail(&self, device_id: &str, root: &str, path: &str, max_px: u32) -> Result<Option<String>> {
        check_root(root).map_err(|e| CoreError::invalid(e.to_string()))?;
        check_path(path).map_err(|e| CoreError::invalid(e.to_string()))?;
        let id = parse_id(device_id)?.to_string();
        let max_px = max_px.clamp(16, 1024);
        // The cache key: device, root, path, the file's size and time, and the size asked for. The
        // file keeps the picture's own extension so a web view can show it.
        let key = |size: u64, modified: u64| {
            let h = Sha256::digest(format!("{id}\0{root}\0{path}\0{size}\0{modified}\0{max_px}").as_bytes());
            data_encoding::HEXLOWER.encode(&h[..16])
        };
        let cached = |k: &str| ["jpg", "png"].iter().map(|e| self.browse.thumbs_dir.join(format!("{k}.{e}"))).find(|p| p.exists());
        let known = self.browse.seen.lock().unwrap().get(&(id.clone(), root.to_string(), path.to_string())).copied();
        if let Some((size, modified)) = known
            && let Some(p) = cached(&key(size, modified))
        {
            return Ok(Some(p.display().to_string()));
        }
        let s = self.storage_session(device_id)?;
        let mut f = streams::fetch(&s, msg::STORAGE_THUMB, json!({ "root": root, "path": path, "max_px": max_px })).await.map_err(refused)?;
        let len = f.head.get("size").and_then(Value::as_u64).unwrap_or(0);
        if len == 0 {
            return Ok(None);
        }
        let bytes = f.read_all(MAX_THUMB).await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        let Some(ext) = crate::media::image_ext(&bytes) else {
            return Err(CoreError::Failed("the thumbnail is neither PNG nor JPEG".into()));
        };
        let size = f.head.get("entry_size").and_then(Value::as_u64).unwrap_or(0);
        let modified = f.head.get("modified").and_then(Value::as_u64).unwrap_or(0);
        self.browse.seen.lock().unwrap().insert((id.clone(), root.to_string(), path.to_string()), (size, modified));
        let p = self.browse.thumbs_dir.join(format!("{}.{ext}", key(size, modified)));
        std::fs::create_dir_all(&self.browse.thumbs_dir).map_err(|e| CoreError::storage(e.to_string()))?;
        let tmp = p.with_extension(format!("{}.tmp", rand::random::<u32>()));
        std::fs::write(&tmp, &bytes).and_then(|_| std::fs::rename(&tmp, &p)).map_err(|e| CoreError::storage(e.to_string()))?;
        trim_dir(&self.browse.thumbs_dir, THUMB_CACHE);
        Ok(Some(p.display().to_string()))
    }

    pub async fn storage_thumbnail_bytes(&self, device_id: &str, root: &str, path: &str, max_px: u32) -> Result<Option<Vec<u8>>> {
        Ok(self.storage_thumbnail(device_id, root, path, max_px).await?.and_then(|p| std::fs::read(p).ok()))
    }

    /// Copies files and folders of another device here as an incoming transfer (`origin: storage`).
    pub async fn storage_fetch(self: &Arc<Self>, device_id: &str, root: &str, paths: &[String], dest_dir: Option<&str>) -> Result<Transfer> {
        check_root(root).map_err(|e| CoreError::invalid(e.to_string()))?;
        if paths.is_empty() {
            return Err(CoreError::invalid("nothing to copy"));
        }
        for p in paths {
            if check_path(p).map_err(|e| CoreError::invalid(e.to_string()))?.is_empty() {
                return Err(CoreError::invalid("the root itself cannot be copied; choose its folders or files"));
            }
        }
        let dest = match dest_dir {
            Some(d) if !Path::new(d).is_absolute() => return Err(CoreError::invalid("dest_dir must be an absolute path")),
            Some(d) => Some(PathBuf::from(d)),
            None => None,
        };
        let s = self.storage_session(device_id)?;
        let mut f = streams::fetch(&s, msg::STORAGE_EXPAND, json!({ "root": root, "paths": paths })).await.map_err(refused)?;
        let mut found: Vec<Found> = vec![];
        loop {
            let Some(frame) = f.reader.recv().await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))? else {
                return Err(CoreError::Unreachable("the answer ended early".into()));
            };
            match frame.ty.as_str() {
                msg::STORAGE_ITEMS => {
                    let items: Vec<Found> = serde_json::from_value(frame.body.get("items").cloned().unwrap_or_default()).unwrap_or_default();
                    found.extend(items);
                    if found.len() > MAX_ITEMS {
                        return Err(CoreError::invalid(format!("more than {MAX_ITEMS} files")));
                    }
                }
                msg::STORAGE_END => break,
                other => return Err(CoreError::Failed(format!("unexpected answer {other}"))),
            }
        }
        if found.is_empty() {
            return Err(CoreError::invalid("nothing to copy (empty folders only?)"));
        }
        for x in &found {
            check_path(&x.path).map_err(|e| CoreError::Failed(format!("the other device listed a bad path: {e}")))?;
        }
        self.start_pull(&s, root, found, dest)
    }

    /// Fetches one file into `<data_dir>/open/` for a quick look and returns its path.
    pub async fn storage_open(&self, device_id: &str, root: &str, path: &str) -> Result<String> {
        check_root(root).map_err(|e| CoreError::invalid(e.to_string()))?;
        let parts = check_path(path).map_err(|e| CoreError::invalid(e.to_string()))?;
        let name = parts.last().and_then(|n| sanitize_component(n)).ok_or_else(|| CoreError::invalid("choose a file"))?;
        let s = self.storage_session(device_id)?;
        let mut f = streams::fetch(&s, msg::STORAGE_GET, json!({ "root": root, "path": path, "offset": 0 })).await.map_err(refused)?;
        let size = f.head.get("size").and_then(Value::as_u64).unwrap_or(0);
        if size > MAX_OPEN {
            return Err(CoreError::Failed(format!("the file is {size} bytes; quick look takes at most {MAX_OPEN}")));
        }
        let bytes = f.read_all(MAX_OPEN as usize).await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        if bytes.len() as u64 != size {
            return Err(CoreError::Unreachable(format!("received {} of {size} bytes", bytes.len())));
        }
        std::fs::create_dir_all(&self.browse.open_dir).map_err(|e| CoreError::storage(e.to_string()))?;
        let target = crate::files::reserve_unique(&self.browse.open_dir.join(&name)).map_err(|e| CoreError::storage(e.to_string()))?;
        std::fs::write(&target, &bytes).map_err(|e| CoreError::storage(e.to_string()))?;
        Ok(target.display().to_string())
    }

    // ---------- serving ----------

    fn serving(&self, s: &Session) -> anyhow::Result<Arc<dyn StorageProvider>> {
        if !self.cap_allowed(&s.peer, STORAGE, CapabilityRole::Source) {
            bail!("storage is not shared with this device");
        }
        self.storage_provider().context("this device shares no storage")
    }

    /// Answers the `storage.*` data-stream requests.
    pub async fn serve_storage(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        let p = self.serving(s)?;
        let root = req.str("root").to_string();
        let path = req.str("path").to_string();
        if req.ty != msg::STORAGE_ROOTS {
            check_root(&root)?;
            check_path(&path)?;
        }
        match req.ty.as_str() {
            msg::STORAGE_ROOTS => {
                let roots = tokio::task::spawn_blocking(move || p.roots()).await?;
                a.ok(json!({ "roots": roots })).await
            }
            msg::STORAGE_LIST => {
                let cursor = req.body.get("cursor").and_then(Value::as_str).map(str::to_string);
                let limit = req.body.get("limit").and_then(Value::as_u64).unwrap_or(DEFAULT_PAGE as u64).clamp(1, MAX_PAGE as u64) as u32;
                let sort: StorageSort = serde_json::from_value(req.body.get("sort").cloned().unwrap_or_default()).unwrap_or(StorageSort::Name);
                let descending = req.bool("descending");
                let (r2, p2) = (root.clone(), path.clone());
                let mut listing = tokio::task::spawn_blocking(move || p.list(r2, p2, cursor, limit, sort, descending)).await?.map_err(fa)?;
                // Whatever the provider says, only plain names, inside the asked folder, bounded.
                listing.entries.retain(|e| check_component(&e.name).is_ok());
                listing.entries.truncate(limit as usize);
                for e in &mut listing.entries {
                    e.path = if path.is_empty() { e.name.clone() } else { format!("{path}/{}", e.name) };
                }
                listing.root = root;
                listing.path = path;
                a.ok(json!({ "listing": listing })).await
            }
            msg::STORAGE_THUMB => {
                let max_px = req.body.get("max_px").and_then(Value::as_u64).unwrap_or(256).clamp(16, 1024) as u32;
                let (r2, p2, pr) = (root.clone(), path.clone(), p.clone());
                let entry = tokio::task::spawn_blocking(move || pr.stat(r2, p2)).await?.map_err(fa)?;
                let thumb = if entry.dir { None } else { tokio::task::spawn_blocking(move || p.thumbnail(root, path, max_px)).await?.map_err(fa)? };
                let thumb = thumb.filter(|t| t.len() <= MAX_THUMB && crate::media::image_ext(t).is_some());
                match thumb {
                    Some(t) => {
                        a.ok(json!({ "size": t.len(), "entry_size": entry.size, "modified": entry.modified })).await?;
                        a.write(&t).await
                    }
                    None => a.ok(json!({ "size": 0 })).await,
                }
            }
            msg::STORAGE_GET => {
                let offset = req.body.get("offset").and_then(Value::as_u64).unwrap_or(0);
                let (r2, p2, pr) = (root.clone(), path.clone(), p.clone());
                let entry = tokio::task::spawn_blocking(move || pr.stat(r2, p2)).await?.map_err(fa)?;
                if entry.dir {
                    bail!("that is a folder");
                }
                if offset > entry.size {
                    bail!("offset beyond the end");
                }
                a.ok(json!({ "size": entry.size })).await?;
                let mut pos = offset;
                while pos < entry.size {
                    let (pr, r2, p2) = (p.clone(), root.clone(), path.clone());
                    let want = CHUNK.min((entry.size - pos) as u32);
                    let chunk = tokio::task::spawn_blocking(move || pr.read(r2, p2, pos, want)).await?.map_err(fa)?;
                    if chunk.is_empty() {
                        bail!("the file is shorter than it was");
                    }
                    a.write(&chunk).await?;
                    pos += chunk.len() as u64;
                }
                Ok(())
            }
            msg::STORAGE_EXPAND => {
                let paths: Vec<String> = serde_json::from_value(req.body.get("paths").cloned().unwrap_or_default()).unwrap_or_default();
                if paths.is_empty() || paths.len() > MAX_ITEMS {
                    bail!("bad path list");
                }
                for x in &paths {
                    check_path(x)?;
                }
                let found = tokio::task::spawn_blocking(move || expand(p.as_ref(), &root, &paths)).await??;
                a.ok(json!({ "count": found.len() })).await?;
                for frame in found.chunks(500) {
                    a.frame(msg::STORAGE_ITEMS, json!({ "items": frame })).await?;
                }
                a.frame(msg::STORAGE_END, json!({})).await
            }
            other => bail!("unsupported request {other}"),
        }
        .inspect(|_| self.ev.debug(format!("[storage] served {} to {}", req.ty, short(&s.peer))))
    }

    /// A writer for an offer that names a folder of this device (`send_files_to`).
    pub(crate) fn storage_target_writer(&self, s: &Session, root: &str, dir: &str) -> anyhow::Result<Arc<dyn crate::files::TransferWriter>> {
        let p = self.serving(s)?;
        check_root(root)?;
        check_path(dir)?;
        let r = p.roots().into_iter().find(|r| r.id == root).context("no such root")?;
        if !r.writable {
            bail!("that folder is read-only");
        }
        let entry = p.stat(root.to_string(), dir.to_string()).map_err(fa)?;
        if !entry.dir {
            bail!("that is not a folder");
        }
        Ok(Arc::new(ProviderWriter { provider: p, root: root.to_string(), dir: dir.to_string(), open: Mutex::new(HashMap::new()) }))
    }
}

/// The files under `paths`: a file as its own name, a folder as its files with names relative to
/// its parent. Bounded by `MAX_ITEMS` and `MAX_EXPAND_DEPTH`.
pub(crate) fn expand(p: &dyn StorageProvider, root: &str, paths: &[String]) -> anyhow::Result<Vec<Found>> {
    fn walk(p: &dyn StorageProvider, root: &str, path: &str, name: &str, depth: usize, out: &mut Vec<Found>) -> anyhow::Result<()> {
        if depth > MAX_EXPAND_DEPTH {
            bail!("folders more than {MAX_EXPAND_DEPTH} deep");
        }
        let mut cursor = None;
        loop {
            let page = p.list(root.into(), path.into(), cursor, MAX_PAGE, StorageSort::Name, false).map_err(fa)?;
            for e in page.entries {
                if check_component(&e.name).is_err() {
                    continue;
                }
                let child = format!("{path}/{}", e.name);
                let child_name = format!("{name}/{}", e.name);
                if e.dir {
                    walk(p, root, &child, &child_name, depth + 1, out)?;
                } else {
                    out.push(Found { path: child, name: child_name, size: e.size, mime: e.mime });
                }
                if out.len() > MAX_ITEMS {
                    bail!("more than {MAX_ITEMS} files");
                }
            }
            match page.next {
                Some(n) => cursor = Some(n),
                None => return Ok(()),
            }
        }
    }
    let mut out = vec![];
    for path in paths {
        let e = p.stat(root.into(), path.clone()).map_err(fa)?;
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        if e.dir {
            walk(p, root, path, &name, 1, &mut out)?;
        } else {
            out.push(Found { path: path.clone(), name, size: e.size, mime: e.mime });
        }
    }
    Ok(out)
}

/// Writes the items of an incoming transfer into a folder of a `StorageProvider`
/// (`send_files_to` from another device). Nested names create nothing: only the file name is kept.
struct ProviderWriter {
    provider: Arc<dyn StorageProvider>,
    root: String,
    dir: String,
    open: Mutex<HashMap<(String, u32), String>>,
}

impl crate::files::TransferWriter for ProviderWriter {
    fn begin(&self, transfer_id: String, item: u32, name: String, mime: Option<String>, size: u64) -> std::result::Result<u64, FileAccessError> {
        // No resume into a provider: an interrupted item starts over in a new file.
        if let Some(h) = self.open.lock().unwrap().remove(&(transfer_id.clone(), item)) {
            self.provider.abort(h);
        }
        let file = name.rsplit('/').next().and_then(sanitize_component).unwrap_or_else(|| "file".into());
        let h = self.provider.create(self.root.clone(), self.dir.clone(), file, mime, size)?;
        self.open.lock().unwrap().insert((transfer_id, item), h);
        Ok(0)
    }

    fn write(&self, transfer_id: String, item: u32, data: Vec<u8>) -> std::result::Result<(), FileAccessError> {
        let h = self.open.lock().unwrap().get(&(transfer_id, item)).cloned().ok_or_else(|| FileAccessError::failed("item not started"))?;
        self.provider.write(h, data)
    }

    fn finish(&self, transfer_id: String, item: u32) -> std::result::Result<String, FileAccessError> {
        let h = self.open.lock().unwrap().remove(&(transfer_id, item)).ok_or_else(|| FileAccessError::failed("item not started"))?;
        self.provider.finish(h)
    }

    fn abort(&self, transfer_id: String, item: u32, _discard: bool) {
        if let Some(h) = self.open.lock().unwrap().remove(&(transfer_id, item)) {
            self.provider.abort(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_must_be_plain_relative_names() {
        assert_eq!(check_path("").unwrap(), Vec::<&str>::new());
        assert_eq!(check_path("DCIM/Camera/IMG_1.jpg").unwrap(), vec!["DCIM", "Camera", "IMG_1.jpg"]);
        for bad in [
            "..",
            "a/../b",
            "./a",
            "a//b",
            "/abs",
            "a/",
            "C:/Windows",
            "C:",
            "\\\\server\\share",
            "a\\b",
            "file.txt:secret",
            "CON",
            "docs/nul.txt",
            "com1",
            "trailing.",
            "space ",
            "ctrl\u{1}x",
            "nul\0",
            "a*b",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?} must be refused");
        }
        assert!(check_path(&"a/".repeat(70)).is_err(), "too deep");
        assert!(check_root("received").is_ok() && check_root("../x").is_err() && check_root("").is_err());
    }

    fn tree() -> (PathBuf, PathBuf) {
        let dir = crate::storage::test_dir("browse");
        let shared = dir.join("shared");
        std::fs::create_dir_all(shared.join("docs/deep")).unwrap();
        std::fs::write(shared.join("a.txt"), b"hello").unwrap();
        std::fs::write(shared.join("docs/b.txt"), b"bb").unwrap();
        std::fs::write(shared.join("docs/deep/c.txt"), b"ccc").unwrap();
        std::fs::write(dir.join("secret.txt"), b"outside").unwrap();
        (dir, shared)
    }

    fn provider(shared: &Path, writable: bool) -> DirStorageProvider {
        DirStorageProvider::new(&[SharedFolder { id: "s".into(), name: "Shared".into(), path: shared.display().to_string(), writable }])
    }

    #[test]
    fn the_builtin_provider_stays_inside_its_folder() {
        let (dir, shared) = tree();
        let p = provider(&shared, true);
        assert_eq!(p.roots().len(), 1);
        let l = p.list("s".into(), "".into(), None, 10, StorageSort::Name, false).unwrap();
        assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), vec![("docs", true), ("a.txt", false)], "folders first");
        assert_eq!(p.read("s".into(), "docs/b.txt".into(), 1, 10).unwrap(), b"b");
        assert!(p.read("s".into(), "../secret.txt".into(), 0, 10).is_err());
        assert!(p.read("s".into(), "nope/../../secret.txt".into(), 0, 10).is_err());
        assert!(p.read("other".into(), "a.txt".into(), 0, 10).is_err(), "unknown root");
        assert!(p.read("s".into(), "docs".into(), 0, 10).is_err(), "a folder is not read");
        // Paging.
        let p1 = p.list("s".into(), "".into(), None, 1, StorageSort::Name, false).unwrap();
        let p2 = p.list("s".into(), "".into(), p1.next.clone(), 1, StorageSort::Name, false).unwrap();
        assert_eq!((p1.entries[0].name.as_str(), p2.entries[0].name.as_str(), p2.next.clone()), ("docs", "a.txt", None));
        // Expansion keeps the structure, relative to the chosen folder's parent.
        let found = expand(&p, "s", &["docs".into(), "a.txt".into()]).unwrap();
        let mut names: Vec<_> = found.iter().map(|f| (f.name.as_str(), f.path.as_str(), f.size)).collect();
        names.sort();
        assert_eq!(names, vec![("a.txt", "a.txt", 5), ("docs/b.txt", "docs/b.txt", 2), ("docs/deep/c.txt", "docs/deep/c.txt", 3)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    fn link(target: &Path, at: &Path) -> bool {
        std::os::unix::fs::symlink(target, at).is_ok()
    }

    #[cfg(windows)]
    fn link(target: &Path, at: &Path) -> bool {
        // A directory junction needs no privilege (symbolic links do, without developer mode).
        if target.is_dir() {
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(at)
                .arg(target)
                .output()
                .is_ok_and(|o| o.status.success())
        } else {
            std::os::windows::fs::symlink_file(target, at).is_ok()
        }
    }

    #[test]
    fn links_and_junctions_out_of_the_folder_are_neither_listed_nor_followed() {
        let (dir, shared) = tree();
        let outside = dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("x.txt"), b"x").unwrap();
        let made_dir = link(&outside, &shared.join("escape"));
        let made_file = link(&dir.join("secret.txt"), &shared.join("secret-link.txt"));
        let inside = link(&shared.join("docs"), &shared.join("docs-again"));
        let p = provider(&shared, false);
        let names: Vec<String> = p.list("s".into(), "".into(), None, 50, StorageSort::Name, false).unwrap().entries.into_iter().map(|e| e.name).collect();
        assert!(!names.contains(&"escape".to_string()) && !names.contains(&"secret-link.txt".to_string()), "{names:?}");
        if made_dir {
            assert!(p.list("s".into(), "escape".into(), None, 50, StorageSort::Name, false).is_err());
            assert!(p.read("s".into(), "escape/x.txt".into(), 0, 10).is_err());
        }
        if made_file {
            assert!(p.read("s".into(), "secret-link.txt".into(), 0, 10).is_err());
        }
        if inside {
            assert!(names.contains(&"docs-again".to_string()), "a link that stays inside is fine");
            assert_eq!(p.read("s".into(), "docs-again/b.txt".into(), 0, 10).unwrap(), b"bb");
        }
        println!("links made: dir {made_dir}, file {made_file}, inside {inside}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn uploads_never_overwrite_and_need_a_writable_folder() {
        let (dir, shared) = tree();
        let ro = provider(&shared, false);
        assert!(ro.create("s".into(), "".into(), "a.txt".into(), None, 1).is_err(), "read-only");
        let p = provider(&shared, true);
        let h = p.create("s".into(), "".into(), "a.txt".into(), None, 3).unwrap();
        p.write(h.clone(), b"new".to_vec()).unwrap();
        let at = p.finish(h).unwrap();
        assert!(at.ends_with("a (1).txt"), "{at}");
        assert_eq!(std::fs::read(shared.join("a.txt")).unwrap(), b"hello", "the existing file is untouched");
        assert!(p.create("s".into(), "../".into(), "x.txt".into(), None, 1).is_err());
        assert!(p.create("s".into(), "a.txt".into(), "x.txt".into(), None, 1).is_err(), "not a folder");
        // A name with separators keeps only a safe single name, inside the folder.
        let h = p.create("s".into(), "docs".into(), "../../evil.txt".into(), None, 1).unwrap();
        let at = p.finish(h).unwrap();
        assert!(Path::new(&at).starts_with(std::fs::canonicalize(shared.join("docs")).unwrap()), "{at}");
        // Aborted: nothing left.
        let h = p.create("s".into(), "".into(), "gone.txt".into(), None, 1).unwrap();
        p.abort(h);
        assert!(!shared.join("gone.txt").exists());
        assert!(std::fs::read_dir(&shared).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".axihub-part")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn thumbnails_are_bounded() {
        let dir = crate::storage::test_dir("thumbs");
        let img = image::RgbImage::from_fn(640, 480, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
        img.save(dir.join("pic.png")).unwrap();
        let t = make_thumbnail(&dir.join("pic.png"), 64).unwrap().unwrap();
        assert_eq!(crate::media::image_ext(&t), Some("jpg"));
        let d = image::load_from_memory(&t).unwrap();
        assert!(d.width() <= 64 && d.height() <= 64);
        // Not a picture, or a lying header: no thumbnail, no panic.
        std::fs::write(dir.join("doc.txt"), b"text").unwrap();
        assert_eq!(make_thumbnail(&dir.join("doc.txt"), 64).unwrap(), None);
        std::fs::write(dir.join("bad.png"), b"\x89PNG\r\n\x1a\nnot really").unwrap();
        assert!(make_thumbnail(&dir.join("bad.png"), 64).is_err());
        // A decompression bomb: a tiny PNG that claims 60000 x 60000 pixels is refused by the limits.
        let mut bomb = vec![];
        {
            let mut enc = png_header(60_000, 60_000);
            bomb.append(&mut enc);
        }
        std::fs::write(dir.join("bomb.png"), &bomb).unwrap();
        assert!(make_thumbnail(&dir.join("bomb.png"), 64).is_err(), "refused before allocating");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A PNG signature and IHDR chunk for a huge 8-bit RGB image, without its pixel data.
    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend(w.to_be_bytes());
        ihdr.extend(h.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        v.extend(13u32.to_be_bytes());
        v.extend(&ihdr);
        let crc = crc32(&ihdr);
        v.extend(crc.to_be_bytes());
        v
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for b in data {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
}
