//! The tool bundle: a pinned scrcpy release (which contains the adb we always use).
//!
//! The release version and the SHA-256 of each archive are written into this file. The
//! checksum is never fetched alongside the download, so a swapped or tampered release asset
//! is rejected. Layout under the directory the caller chooses:
//!
//! ```text
//! <base>/scrcpy-v5.0.1-win64/      the extracted release, plus axihub-bundle.json
//! <base>/.downloads/               the archive while it downloads (deleted afterwards)
//! ```

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc::UnboundedSender;

/// The scrcpy release this build of the library is pinned to.
pub const PINNED_SCRCPY_VERSION: &str = "v5.0.1";

const MARKER_FILE: &str = "axihub-bundle.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    WindowsX64,
    LinuxX64,
}

impl Platform {
    /// The platform this program is running on.
    pub fn current() -> Result<Platform> {
        if cfg!(all(windows, target_arch = "x86_64")) {
            Ok(Platform::WindowsX64)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Ok(Platform::LinuxX64)
        } else {
            Err(Error::UnsupportedPlatform(format!(
                "scrcpy releases are pinned for Windows x86-64 and Linux x86-64 only (this is {} {})",
                std::env::consts::OS,
                std::env::consts::ARCH
            )))
        }
    }

    fn exe(self, name: &str) -> String {
        match self {
            Platform::WindowsX64 => format!("{name}.exe"),
            Platform::LinuxX64 => name.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFormat {
    Zip,
    TarGz,
}

/// One pinned release archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseSpec {
    pub version: String,
    pub platform: Platform,
    pub archive_name: String,
    pub url: String,
    /// Lower-case hex SHA-256 of the archive.
    pub sha256: String,
    pub format: ArchiveFormat,
    /// False for platforms whose bundle was never run in this project's verification.
    pub verified: bool,
}

impl ReleaseSpec {
    /// The pinned release for a platform.
    pub fn pinned(platform: Platform) -> ReleaseSpec {
        let (archive_name, sha256, format, verified) = match platform {
            Platform::WindowsX64 => (
                "scrcpy-win64-v5.0.1.zip",
                "b12a2c4ee8be317422451fc7dcf8ee20a71b5ea7ef9ad73ddd825a25316227a5",
                ArchiveFormat::Zip,
                true,
            ),
            // The hash is the one published for the release and was re-computed on the
            // downloaded tarball. The archive was inspected but never run on Linux: unverified.
            Platform::LinuxX64 => (
                "scrcpy-linux-x86_64-v5.0.1.tar.gz",
                "9f969d30cc574816077edecda65719c1c70b0aee1df1ba5fa00779ac07b8fd6e",
                ArchiveFormat::TarGz,
                false,
            ),
        };
        ReleaseSpec {
            version: PINNED_SCRCPY_VERSION.to_string(),
            platform,
            archive_name: archive_name.to_string(),
            url: format!(
                "https://github.com/Genymobile/scrcpy/releases/download/{PINNED_SCRCPY_VERSION}/{archive_name}"
            ),
            sha256: sha256.to_string(),
            format,
            verified,
        }
    }

    /// Name of the directory under the base directory that holds this release.
    pub fn dir_name(&self) -> String {
        let plat = match self.platform {
            Platform::WindowsX64 => "win64",
            Platform::LinuxX64 => "linux-x86_64",
        };
        format!("scrcpy-{}-{}", self.version, plat)
    }
}

/// A usable set of tools: scrcpy, the scrcpy server file, and the adb that ships with them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolBundle {
    pub dir: PathBuf,
    pub adb: PathBuf,
    pub scrcpy: PathBuf,
    pub scrcpy_server: PathBuf,
    pub version: String,
    pub platform: Platform,
}

#[derive(Debug, Serialize, Deserialize)]
struct Marker {
    scrcpy_version: String,
    platform: Platform,
    archive_sha256: String,
    files: Vec<MarkerFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MarkerFile {
    path: String,
    size: u64,
    sha256: String,
}

impl ToolBundle {
    fn from_dir_for(dir: &Path, version: &str, platform: Platform) -> ToolBundle {
        ToolBundle {
            dir: dir.to_path_buf(),
            adb: dir.join(platform.exe("adb")),
            scrcpy: dir.join(platform.exe("scrcpy")),
            scrcpy_server: dir.join("scrcpy-server"),
            version: version.to_string(),
            platform,
        }
    }

    /// Use an existing directory that already holds `adb`, `scrcpy` and `scrcpy-server`, such
    /// as a hand-unpacked release. Only checks that the files exist; it does not check them
    /// against the pinned checksum. Prefer [`ensure_bundle`].
    pub fn from_existing_dir(dir: &Path) -> Result<ToolBundle> {
        let platform = Platform::current()?;
        let b = ToolBundle::from_dir_for(dir, "unknown", platform);
        for (what, p) in [("adb", &b.adb), ("scrcpy", &b.scrcpy), ("scrcpy-server", &b.scrcpy_server)] {
            if !p.is_file() {
                return Err(Error::BundleInvalid {
                    path: dir.display().to_string(),
                    reason: format!("{what} is missing ({})", p.display()),
                });
            }
        }
        Ok(b)
    }

    /// Return the bundle under `base` for `spec` if it is present and every file still matches
    /// what was recorded when it was installed; `None` if there is nothing valid there.
    pub async fn detect(base: &Path, spec: &ReleaseSpec) -> Option<ToolBundle> {
        let dir = base.join(spec.dir_name());
        let spec = spec.clone();
        tokio::task::spawn_blocking(move || validate_dir(&dir, &spec).ok()).await.ok().flatten()
    }
}

fn validate_dir(dir: &Path, spec: &ReleaseSpec) -> std::result::Result<ToolBundle, String> {
    let text = std::fs::read_to_string(dir.join(MARKER_FILE)).map_err(|e| format!("no marker: {e}"))?;
    let marker: Marker = serde_json::from_str(&text).map_err(|e| format!("bad marker: {e}"))?;
    if marker.scrcpy_version != spec.version || marker.platform != spec.platform {
        return Err("marker is for another version".into());
    }
    if marker.archive_sha256 != spec.sha256 {
        return Err("marker was written for an archive with a different checksum".into());
    }
    for f in &marker.files {
        let p = dir.join(&f.path);
        let meta = std::fs::metadata(&p).map_err(|e| format!("{}: {e}", f.path))?;
        if meta.len() != f.size {
            return Err(format!("{} has changed size", f.path));
        }
        if sha256_file(&p).map_err(|e| e.to_string())? != f.sha256 {
            return Err(format!("{} has changed", f.path));
        }
    }
    let b = ToolBundle::from_dir_for(dir, &spec.version, spec.platform);
    for p in [&b.adb, &b.scrcpy, &b.scrcpy_server] {
        if !p.is_file() {
            return Err(format!("{} missing", p.display()));
        }
    }
    Ok(b)
}

fn sha256_file(p: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Progress of [`ensure_bundle`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum BundleEvent {
    /// Looking for an existing valid bundle.
    Checking,
    /// A valid bundle was found; nothing will be downloaded.
    Reusing { dir: PathBuf },
    Downloading { received: u64, total: Option<u64> },
    /// The download finished; checking it against the pinned checksum.
    Verifying,
    Verified,
    Extracting { done: u64, total: Option<u64> },
    Ready { dir: PathBuf, reused: bool },
}

#[derive(Debug, Clone, Default)]
pub struct FetchOptions {
    /// Use this release instead of the pinned one for the current platform (the checksum in
    /// the spec still applies). Mostly for tests.
    pub spec: Option<ReleaseSpec>,
    /// Download from this URL instead of `spec.url`. The pinned checksum still has to match,
    /// so this cannot be used to substitute different content.
    pub url_override: Option<String>,
    /// Ignore an existing bundle and download again.
    pub force: bool,
}

/// Make sure a valid bundle exists under `base` and return it: reuse the existing one, or
/// download the pinned release, verify its SHA-256, unpack it and record what was installed.
pub async fn ensure_bundle(
    base: &Path,
    opts: FetchOptions,
    events: Option<UnboundedSender<BundleEvent>>,
) -> Result<ToolBundle> {
    let emit = |e: BundleEvent| {
        if let Some(tx) = &events {
            let _ = tx.send(e);
        }
    };
    let spec = match &opts.spec {
        Some(s) => s.clone(),
        None => ReleaseSpec::pinned(Platform::current()?),
    };
    emit(BundleEvent::Checking);
    if !opts.force
        && let Some(b) = ToolBundle::detect(base, &spec).await {
            emit(BundleEvent::Reusing { dir: b.dir.clone() });
            emit(BundleEvent::Ready { dir: b.dir.clone(), reused: true });
            return Ok(b);
        }

    tokio::fs::create_dir_all(base)
        .await
        .map_err(|e| Error::io(format!("could not create {}", base.display()), e))?;
    let dl_dir = base.join(".downloads");
    tokio::fs::create_dir_all(&dl_dir)
        .await
        .map_err(|e| Error::io(format!("could not create {}", dl_dir.display()), e))?;
    let archive = dl_dir.join(format!("{}.part", spec.archive_name));

    let url = opts.url_override.clone().unwrap_or_else(|| spec.url.clone());
    let actual = download(&url, &archive, &events).await?;

    emit(BundleEvent::Verifying);
    if actual != spec.sha256 {
        let _ = tokio::fs::remove_file(&archive).await;
        let _ = tokio::fs::remove_dir(&dl_dir).await;
        return Err(Error::ChecksumMismatch {
            name: spec.archive_name.clone(),
            expected: spec.sha256.clone(),
            actual,
        });
    }
    emit(BundleEvent::Verified);

    let bundle = install_archive(base, &archive, &spec, events.clone()).await;
    let _ = tokio::fs::remove_file(&archive).await;
    let _ = tokio::fs::remove_dir(&dl_dir).await; // only if empty
    let bundle = bundle?;
    emit(BundleEvent::Ready { dir: bundle.dir.clone(), reused: false });
    Ok(bundle)
}

/// Verify a local archive against the spec's checksum and install it. Used by
/// [`ensure_bundle`] and directly by tests.
pub async fn install_local_archive(
    base: &Path,
    archive: &Path,
    spec: &ReleaseSpec,
) -> Result<ToolBundle> {
    let p = archive.to_path_buf();
    let actual = tokio::task::spawn_blocking(move || sha256_file(&p))
        .await
        .map_err(|e| Error::Archive(e.to_string()))?
        .map_err(|e| Error::io(format!("could not read {}", archive.display()), e))?;
    if actual != spec.sha256 {
        return Err(Error::ChecksumMismatch {
            name: spec.archive_name.clone(),
            expected: spec.sha256.clone(),
            actual,
        });
    }
    tokio::fs::create_dir_all(base)
        .await
        .map_err(|e| Error::io(format!("could not create {}", base.display()), e))?;
    install_archive(base, archive, spec, None).await
}

async fn download(
    url: &str,
    dest: &Path,
    events: &Option<UnboundedSender<BundleEvent>>,
) -> Result<String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("axihub-devicetools/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| Error::Download(e.to_string()))?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| Error::Download(format!("could not reach {url}: {e}")))?;
    if !resp.status().is_success() {
        return Err(Error::Download(format!("{url} answered HTTP {}", resp.status())));
    }
    let total = resp.content_length();
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| Error::io(format!("could not create {}", dest.display()), e))?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let mut last = Instant::now() - Duration::from_secs(1);
    let send = |received: u64| {
        if let Some(tx) = events {
            let _ = tx.send(BundleEvent::Downloading { received, total });
        }
    };
    loop {
        // A stalled connection must not hang forever either.
        let chunk = match tokio::time::timeout(Duration::from_secs(60), resp.chunk()).await {
            Err(_) => {
                drop(file);
                let _ = tokio::fs::remove_file(dest).await;
                return Err(Error::Download("the download stalled for 60 s".into()));
            }
            Ok(Err(e)) => {
                drop(file);
                let _ = tokio::fs::remove_file(dest).await;
                return Err(Error::Download(format!("the download was interrupted: {e}")));
            }
            Ok(Ok(c)) => c,
        };
        let Some(chunk) = chunk else { break };
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|e| Error::io(format!("could not write {}", dest.display()), e))?;
        received += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(100) {
            last = Instant::now();
            send(received);
        }
    }
    file.flush().await.map_err(|e| Error::io("could not flush the download", e))?;
    send(received);
    Ok(hex(&hasher.finalize()))
}

async fn install_archive(
    base: &Path,
    archive: &Path,
    spec: &ReleaseSpec,
    events: Option<UnboundedSender<BundleEvent>>,
) -> Result<ToolBundle> {
    let base = base.to_path_buf();
    let archive = archive.to_path_buf();
    let spec = spec.clone();
    tokio::task::spawn_blocking(move || install_archive_blocking(&base, &archive, &spec, events.as_ref()))
        .await
        .map_err(|e| Error::Archive(format!("unpacking task failed: {e}")))?
}

fn install_archive_blocking(
    base: &Path,
    archive: &Path,
    spec: &ReleaseSpec,
    events: Option<&UnboundedSender<BundleEvent>>,
) -> Result<ToolBundle> {
    let stage = base.join(format!(".stage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| Error::io("could not create the staging directory", e))?;
    let result = (|| -> Result<()> {
        match spec.format {
            ArchiveFormat::Zip => unpack_zip(archive, &stage, events)?,
            ArchiveFormat::TarGz => unpack_tar_gz(archive, &stage, events)?,
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(e);
    }

    // The release archives hold a single top-level folder; use it if present.
    let mut inner = stage.clone();
    let entries: Vec<_> = std::fs::read_dir(&stage)
        .map_err(|e| Error::io("could not list the unpacked files", e))?
        .filter_map(|e| e.ok())
        .collect();
    if entries.len() == 1 && entries[0].path().is_dir() {
        inner = entries[0].path();
    }

    let b = ToolBundle::from_dir_for(&inner, &spec.version, spec.platform);
    for (what, p) in [("adb", &b.adb), ("scrcpy", &b.scrcpy), ("scrcpy-server", &b.scrcpy_server)] {
        if !p.is_file() {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(Error::BundleInvalid {
                path: archive.display().to_string(),
                reason: format!("the archive does not contain {what}"),
            });
        }
    }

    let mut files = Vec::new();
    collect_files(&inner, &inner, &mut files).map_err(|e| Error::io("could not index the unpacked files", e))?;
    let marker = Marker {
        scrcpy_version: spec.version.clone(),
        platform: spec.platform,
        archive_sha256: spec.sha256.clone(),
        files,
    };
    std::fs::write(
        inner.join(MARKER_FILE),
        serde_json::to_vec_pretty(&marker).map_err(|e| Error::Archive(e.to_string()))?,
    )
    .map_err(|e| Error::io("could not write the bundle marker", e))?;

    let final_dir = base.join(spec.dir_name());
    if final_dir.exists() {
        std::fs::remove_dir_all(&final_dir)
            .map_err(|e| Error::io(format!("could not replace {}", final_dir.display()), e))?;
    }
    std::fs::rename(&inner, &final_dir)
        .map_err(|e| Error::io(format!("could not move the bundle into {}", final_dir.display()), e))?;
    let _ = std::fs::remove_dir_all(&stage);
    Ok(ToolBundle::from_dir_for(&final_dir, &spec.version, spec.platform))
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<MarkerFile>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            collect_files(root, &p, out)?;
        } else if e.file_name() != MARKER_FILE {
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            out.push(MarkerFile { path: rel, size: std::fs::metadata(&p)?.len(), sha256: sha256_file(&p)? });
        }
    }
    Ok(())
}

fn unpack_zip(archive: &Path, dest: &Path, events: Option<&UnboundedSender<BundleEvent>>) -> Result<()> {
    let f = std::fs::File::open(archive).map_err(|e| Error::io("could not open the archive", e))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| Error::Archive(e.to_string()))?;
    let total = zip.len() as u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| Error::Archive(e.to_string()))?;
        // `enclosed_name` rejects absolute paths and `..`, so nothing is written outside `dest`.
        let Some(rel) = entry.enclosed_name() else {
            return Err(Error::Archive(format!("unsafe path in archive: {}", entry.name())));
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| Error::io("could not create a directory", e))?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| Error::io("could not create a directory", e))?;
            }
            let mut w = std::fs::File::create(&out)
                .map_err(|e| Error::io(format!("could not create {}", out.display()), e))?;
            std::io::copy(&mut entry, &mut w).map_err(|e| Error::Archive(e.to_string()))?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode));
            }
        }
        if let Some(tx) = events {
            let _ = tx.send(BundleEvent::Extracting { done: i as u64 + 1, total: Some(total) });
        }
    }
    Ok(())
}

fn unpack_tar_gz(archive: &Path, dest: &Path, events: Option<&UnboundedSender<BundleEvent>>) -> Result<()> {
    let f = std::fs::File::open(archive).map_err(|e| Error::io("could not open the archive", e))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(f));
    for (index, entry) in tar.entries().map_err(|e| Error::Archive(e.to_string()))?.enumerate() {
        let mut entry = entry.map_err(|e| Error::Archive(e.to_string()))?;
        // `unpack_in` refuses paths that would escape `dest` and keeps the file mode.
        let ok = entry.unpack_in(dest).map_err(|e| Error::Archive(e.to_string()))?;
        if !ok {
            return Err(Error::Archive("unsafe path in archive".into()));
        }
        if let Some(tx) = events {
            let _ = tx.send(BundleEvent::Extracting { done: index as u64 + 1, total: None });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    pub(crate) fn make_zip(path: &Path, inner: &str, files: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in files {
            z.start_file(format!("{inner}/{name}"), opts).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    fn spec_for(path: &Path) -> ReleaseSpec {
        let mut s = ReleaseSpec::pinned(Platform::current().unwrap());
        s.sha256 = sha256_file(path).unwrap();
        s.format = ArchiveFormat::Zip;
        s.archive_name = "test.zip".into();
        s
    }

    fn files() -> Vec<(&'static str, &'static [u8])> {
        let platform = Platform::current().unwrap();
        let adb: &'static str = Box::leak(platform.exe("adb").into_boxed_str());
        let scrcpy: &'static str = Box::leak(platform.exe("scrcpy").into_boxed_str());
        vec![(adb, b"adb-bytes"), (scrcpy, b"scrcpy-bytes"), ("scrcpy-server", b"server-bytes")]
    }

    #[test]
    fn pinned_hashes_are_well_formed() {
        for p in [Platform::WindowsX64, Platform::LinuxX64] {
            let s = ReleaseSpec::pinned(p);
            assert_eq!(s.sha256.len(), 64);
            assert!(s.sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(s.url.starts_with("https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/"));
            assert!(s.url.ends_with(&s.archive_name));
        }
        assert!(ReleaseSpec::pinned(Platform::WindowsX64).verified);
        assert!(!ReleaseSpec::pinned(Platform::LinuxX64).verified);
    }

    #[tokio::test]
    async fn install_detect_and_reuse() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("a.zip");
        make_zip(&zip, "scrcpy-test", &files());
        let spec = spec_for(&zip);
        let base = tmp.path().join("tools");

        assert!(ToolBundle::detect(&base, &spec).await.is_none());
        let b = install_local_archive(&base, &zip, &spec).await.unwrap();
        assert!(b.adb.is_file() && b.scrcpy.is_file() && b.scrcpy_server.is_file());
        assert!(ToolBundle::detect(&base, &spec).await.is_some());

        // ensure_bundle reuses it without touching the network (the URL is unreachable).
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let again = ensure_bundle(
            &base,
            FetchOptions { spec: Some(spec.clone()), url_override: Some("http://127.0.0.1:9/x".into()), force: false },
            Some(tx),
        )
        .await
        .unwrap();
        assert_eq!(again, b);
        let mut saw_reuse = false;
        while let Ok(e) = rx.try_recv() {
            saw_reuse |= matches!(e, BundleEvent::Reusing { .. });
        }
        assert!(saw_reuse);

        // Tampering with a file invalidates the bundle.
        std::fs::write(&b.adb, b"evil").unwrap();
        assert!(ToolBundle::detect(&base, &spec).await.is_none());
    }

    #[tokio::test]
    async fn wrong_checksum_is_rejected_and_nothing_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("a.zip");
        make_zip(&zip, "scrcpy-test", &files());
        let mut spec = spec_for(&zip);
        spec.sha256 = "0".repeat(64);
        let base = tmp.path().join("tools");
        let err = install_local_archive(&base, &zip, &spec).await.unwrap_err();
        assert!(matches!(err, Error::ChecksumMismatch { .. }), "{err}");
        assert!(!base.join(spec.dir_name()).exists());
    }

    #[tokio::test]
    async fn archive_missing_adb_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("a.zip");
        make_zip(&zip, "x", &[("readme.txt", b"hi")]);
        let spec = spec_for(&zip);
        let err = install_local_archive(&tmp.path().join("t"), &zip, &spec).await.unwrap_err();
        assert!(matches!(err, Error::BundleInvalid { .. }), "{err}");
    }

    /// A tiny HTTP server that serves `body` once per connection.
    async fn serve(body: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else { return };
                let body = body.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf).await;
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        format!("http://127.0.0.1:{port}/a.zip")
    }

    #[tokio::test]
    async fn download_verify_install_and_corrupted_download_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("a.zip");
        make_zip(&zip, "scrcpy-test", &files());
        let good = std::fs::read(&zip).unwrap();
        let spec = spec_for(&zip);

        // Good download installs, with progress events.
        let url = serve(good.clone()).await;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let base = tmp.path().join("ok");
        let b = ensure_bundle(
            &base,
            FetchOptions { spec: Some(spec.clone()), url_override: Some(url), force: false },
            Some(tx),
        )
        .await
        .unwrap();
        assert!(b.adb.is_file());
        let mut kinds = Vec::new();
        while let Ok(e) = rx.try_recv() {
            kinds.push(match e {
                BundleEvent::Checking => "checking",
                BundleEvent::Downloading { .. } => "downloading",
                BundleEvent::Verifying => "verifying",
                BundleEvent::Verified => "verified",
                BundleEvent::Extracting { .. } => "extracting",
                BundleEvent::Ready { .. } => "ready",
                BundleEvent::Reusing { .. } => "reusing",
            });
        }
        for k in ["checking", "downloading", "verifying", "verified", "extracting", "ready"] {
            assert!(kinds.contains(&k), "missing {k} in {kinds:?}");
        }
        assert!(!base.join(".downloads").join("test.zip.part").exists(), "archive should be deleted");

        // One flipped byte is rejected, the partial file is deleted and nothing is installed.
        let mut bad = good.clone();
        let mid = bad.len() / 2;
        bad[mid] ^= 0xFF;
        let url = serve(bad).await;
        let base2 = tmp.path().join("bad");
        let err = ensure_bundle(
            &base2,
            FetchOptions { spec: Some(spec.clone()), url_override: Some(url), force: false },
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, Error::ChecksumMismatch { .. }), "{err}");
        assert!(!base2.join(spec.dir_name()).exists());
        assert!(!base2.join(".downloads").join("test.zip.part").exists());
    }

    #[tokio::test]
    async fn http_error_is_a_download_error() {
        let tmp = tempfile::tempdir().unwrap();
        let spec = ReleaseSpec::pinned(Platform::current().unwrap());
        let err = ensure_bundle(
            tmp.path(),
            FetchOptions { spec: Some(spec), url_override: Some("http://127.0.0.1:9/nothing".into()), force: false },
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, Error::Download(_)), "{err}");
    }
}
