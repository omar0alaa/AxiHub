//! The adb server and every adb call.
//!
//! Rules this module enforces:
//! * The adb used is always the one inside the bundle.
//! * The server is started by us, detached, with null stdio and no inherited handles, before
//!   any command that could start it implicitly. (The spike hung because a command that
//!   started the server itself left the server holding the command's output pipes.)
//! * Every call has a timeout; no call waits for a pipe to close after its process exited.
//! * A server that is already running is looked at with a raw socket query that cannot make a
//!   client kill it. If its protocol version differs from the bundled adb's, it is left alone
//!   and an error is returned, unless the caller asked for it to be replaced.

use crate::bundle::ToolBundle;
use crate::devices::DeviceInfo;
use crate::error::{Error, Result};
use crate::parse::{parse_adb_build_version, parse_adb_protocol_version};
use crate::detached::spawn_detached;
use crate::process::{CmdOutput, run_capture};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const DEFAULT_ADB_PORT: u16 = 5037;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MismatchPolicy {
    /// Leave a server with a different protocol version alone and return an error.
    Fail,
    /// Stop it (with the server's own `kill` command) and start the bundled one. Only for
    /// when the user has agreed that AxiHub may stop their adb server.
    Replace,
}

#[derive(Debug, Clone)]
pub struct AdbOptions {
    /// The adb server port. Use a port other than 5037 to keep AxiHub's server entirely
    /// separate from any other adb on the machine.
    pub port: u16,
    pub on_version_mismatch: MismatchPolicy,
    /// Timeout for ordinary calls.
    pub timeout: Duration,
    /// How long to wait for a freshly started server to answer.
    pub server_start_timeout: Duration,
    /// How long [`Adb::list_devices`] reuses a device's properties and addresses (model,
    /// Android version, IP addresses, ...) before asking the device again. Each refresh is a
    /// shell round trip per online device. A device that goes offline or disappears loses its
    /// entry at once. `Duration::ZERO` asks every time; [`Adb::list_devices_fresh`] does that
    /// for one call.
    pub details_ttl: Duration,
}

impl Default for AdbOptions {
    fn default() -> Self {
        AdbOptions {
            port: DEFAULT_ADB_PORT,
            on_version_mismatch: MismatchPolicy::Fail,
            timeout: Duration::from_secs(15),
            server_start_timeout: Duration::from_secs(10),
            details_ttl: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
    pub port: u16,
    pub running: bool,
    /// Protocol version the running server reports (41 for adb 1.0.41).
    pub server_protocol: Option<u32>,
    /// Protocol version of the bundled adb client.
    pub bundled_protocol: Option<u32>,
    /// Build string of the bundled adb, for example `37.0.1-15733141`.
    pub bundled_build: Option<String>,
    /// Whether the bundled adb can talk to the running server without replacing it. `None`
    /// when no server is running.
    pub compatible: Option<bool>,
    /// Set only in the value [`Adb::ensure_server`] returns: that call launched the server
    /// because none answered (or replaced a mismatched one). False when it found a server
    /// already running, and always false from [`Adb::server_status`]. A server another program
    /// starts in the same instant can still be reported as started by this call.
    #[serde(default)]
    pub started: bool,
    /// Set together with `started` when the server that was running had a different protocol
    /// version and [`MismatchPolicy::Replace`] stopped it first.
    #[serde(default)]
    pub replaced: bool,
}

/// Result of an adb call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdbOutput {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl From<CmdOutput> for AdbOutput {
    fn from(o: CmdOutput) -> Self {
        AdbOutput { success: o.success, exit_code: o.code, stdout: o.stdout, stderr: o.stderr }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Probe {
    NotRunning,
    Adb(u32),
    /// Something answers on the port but it is not an adb server.
    Foreign,
}

struct Inner {
    bundle: ToolBundle,
    opts: AdbOptions,
    ensure_lock: tokio::sync::Mutex<()>,
    client_info: tokio::sync::OnceCell<(Option<u32>, Option<String>)>,
    /// Device properties by adb serial, with when they were read (see `AdbOptions::details_ttl`).
    details: Mutex<HashMap<String, (Instant, DeviceInfo)>>,
}

/// Handle on the bundled adb. Cheap to clone; all clones share one server and one lock.
#[derive(Clone)]
pub struct Adb {
    inner: Arc<Inner>,
}

impl Adb {
    pub fn new(bundle: ToolBundle, opts: AdbOptions) -> Adb {
        Adb {
            inner: Arc::new(Inner {
                bundle,
                opts,
                ensure_lock: tokio::sync::Mutex::new(()),
                client_info: tokio::sync::OnceCell::new(),
                details: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn bundle(&self) -> &ToolBundle {
        &self.inner.bundle
    }

    pub fn options(&self) -> &AdbOptions {
        &self.inner.opts
    }

    pub fn port(&self) -> u16 {
        self.inner.opts.port
    }

    /// Environment that points adb, and any scrcpy we start, at our adb and port.
    pub(crate) fn env(&self) -> Vec<(String, String)> {
        vec![("ANDROID_ADB_SERVER_PORT".to_string(), self.inner.opts.port.to_string())]
    }

    pub(crate) fn scrcpy_env(&self) -> Vec<(String, String)> {
        let b = &self.inner.bundle;
        let mut e = self.env();
        e.push(("ADB".into(), b.adb.display().to_string()));
        e.push(("SCRCPY_SERVER_PATH".into(), b.scrcpy_server.display().to_string()));
        e
    }

    async fn client_info(&self) -> &(Option<u32>, Option<String>) {
        self.inner
            .client_info
            .get_or_init(|| async {
                // `adb version` only talks to the client, never to the server.
                match run_capture(
                    &self.inner.bundle.adb,
                    &["version"],
                    &self.env(),
                    Duration::from_secs(10),
                    "adb version",
                )
                .await
                {
                    Ok(o) => (parse_adb_protocol_version(&o.stdout), parse_adb_build_version(&o.stdout)),
                    Err(_) => (None, None),
                }
            })
            .await
    }

    async fn probe(&self) -> Probe {
        probe_port(self.inner.opts.port).await
    }

    /// What is running on the adb port, and whether the bundled adb can use it. Never starts
    /// or stops anything.
    pub async fn server_status(&self) -> ServerStatus {
        let (bundled_protocol, bundled_build) = self.client_info().await.clone();
        let server_protocol = match self.probe().await {
            Probe::Adb(v) => Some(v),
            _ => None,
        };
        ServerStatus {
            port: self.inner.opts.port,
            running: server_protocol.is_some(),
            server_protocol,
            bundled_protocol,
            bundled_build,
            compatible: server_protocol.map(|s| bundled_protocol.is_none_or(|b| b == s)),
            started: false,
            replaced: false,
        }
    }

    /// The cached properties of a device, if they are younger than `max_age` (`None`: any age).
    pub(crate) fn cached_details(&self, serial: &str, max_age: Option<Duration>) -> Option<DeviceInfo> {
        let c = self.inner.details.lock().unwrap();
        let (at, d) = c.get(serial)?;
        max_age.is_none_or(|m| at.elapsed() < m).then(|| d.clone())
    }

    pub(crate) fn cache_details(&self, d: &DeviceInfo) {
        self.inner.details.lock().unwrap().insert(d.serial.clone(), (Instant::now(), d.clone()));
    }

    /// Forget the cached properties of every device not in `keep`.
    pub(crate) fn retain_details(&self, keep: &[&str]) {
        self.inner.details.lock().unwrap().retain(|s, _| keep.contains(&s.as_str()));
    }

    pub(crate) fn details_ttl(&self) -> Duration {
        self.inner.opts.details_ttl
    }

    /// Make sure a usable adb server is running; start one if not. See the module docs for
    /// how this avoids hanging and avoids killing a server the user may be using.
    pub async fn ensure_server(&self) -> Result<ServerStatus> {
        let _g = self.inner.ensure_lock.lock().await;
        let port = self.inner.opts.port;
        let (bundled, _) = self.client_info().await.clone();
        let mut replaced = false;

        match self.probe().await {
            Probe::Adb(running) => {
                if bundled.is_none_or(|b| b == running) {
                    return Ok(self.server_status().await);
                }
                match self.inner.opts.on_version_mismatch {
                    MismatchPolicy::Fail => {
                        return Err(Error::ServerVersionMismatch {
                            port,
                            running,
                            bundled: bundled.unwrap_or(0),
                        });
                    }
                    MismatchPolicy::Replace => {
                        self.kill_server_locked().await?;
                        replaced = true;
                    }
                }
            }
            Probe::Foreign => {
                return Err(Error::ServerStart {
                    port,
                    reason: "another program is using that port. Choose a different adb port".into(),
                });
            }
            Probe::NotRunning => {}
        }

        let mut starter = spawn_detached(&self.inner.bundle.adb, &["start-server"], &self.env())
            .map_err(|e| Error::ServerStart { port, reason: format!("could not run adb: {e}") })?;
        let deadline = Instant::now() + self.inner.opts.server_start_timeout;
        let mut starter_failed: Option<String> = None;
        loop {
            if let Probe::Adb(_) = self.probe().await {
                break;
            }
            if starter_failed.is_none()
                && let Some(code) = starter.exit_code()
                    && code != 0 {
                        starter_failed = Some(format!("`adb start-server` exited with code {code}"));
                    }
            if Instant::now() >= deadline {
                starter.kill();
                return Err(Error::ServerStart {
                    port,
                    reason: starter_failed.unwrap_or_else(|| {
                        format!(
                            "no answer from the server after {} s (a firewall or antivirus may be blocking it)",
                            self.inner.opts.server_start_timeout.as_secs()
                        )
                    }),
                });
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // The launcher exits on its own now that the server is up; it holds no handle of ours,
        // so there is nothing to wait for.
        let mut status = self.server_status().await;
        status.started = true;
        status.replaced = replaced;
        Ok(status)
    }

    /// Stop the adb server on our port. Explicit action: the library never calls this by
    /// itself except under [`MismatchPolicy::Replace`].
    pub async fn kill_server(&self) -> Result<()> {
        let _g = self.inner.ensure_lock.lock().await;
        self.kill_server_locked().await
    }

    async fn kill_server_locked(&self) -> Result<()> {
        let port = self.inner.opts.port;
        if let Ok(Ok(mut s)) = tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(("127.0.0.1", port))).await {
            let _ = s.write_all(b"0009host:kill").await;
            let mut buf = [0u8; 8];
            let _ = tokio::time::timeout(Duration::from_secs(2), s.read(&mut buf)).await;
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.probe().await != Probe::NotRunning {
            if Instant::now() >= deadline {
                return Err(Error::ServerStart { port, reason: "the old adb server did not stop".into() });
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    /// Run an adb command (arguments exactly as for the command line) with a timeout. The
    /// server is checked first, so the command can never start it implicitly.
    pub async fn command(&self, args: &[&str], timeout: Duration) -> Result<AdbOutput> {
        self.ensure_server().await?;
        self.run(args, timeout).await.map(Into::into)
    }

    /// Run an adb command without first making sure the server is running, so adb may start
    /// one itself. Exists to test that such a call still returns; do not use it otherwise.
    #[doc(hidden)]
    pub async fn run_without_server_check(&self, args: &[&str], timeout: Duration) -> Result<AdbOutput> {
        self.run(args, timeout).await.map(Into::into)
    }

    pub(crate) async fn run(&self, args: &[&str], timeout: Duration) -> Result<CmdOutput> {
        // Only for callers that already ensured the server (or are about to).
        run_capture(&self.inner.bundle.adb, args, &self.env(), timeout, &format!("adb {}", args.join(" "))).await
    }

    /// Like [`Adb::command`] but with the default timeout, failing if adb reports failure.
    pub(crate) async fn run_ok(&self, args: &[&str]) -> Result<CmdOutput> {
        self.ensure_server().await?;
        let o = self.run(args, self.inner.opts.timeout).await?;
        if o.success { Ok(o) } else { Err(Error::Adb(o.combined())) }
    }

    /// `adb -s <serial> shell <cmd>` (the command is sent as one argument, so the device's
    /// shell interprets it). Errors that mean "no such device / not authorised / offline" are
    /// mapped to specific errors. Returns the output even if the remote command failed.
    pub async fn shell(&self, serial: &str, cmd: &str, timeout: Duration) -> Result<AdbOutput> {
        self.shell_inner(serial, cmd, timeout, true).await
    }

    /// `shell`, optionally without making sure the server runs first (for a caller that was
    /// asked never to start one; adb itself would start it if it is down, so such a caller must
    /// have just seen it running).
    pub(crate) async fn shell_inner(&self, serial: &str, cmd: &str, timeout: Duration, ensure: bool) -> Result<AdbOutput> {
        if ensure {
            self.ensure_server().await?;
        }
        let o = self.run(&["-s", serial, "shell", cmd], timeout).await?;
        if !o.success
            && let Some(e) = classify_adb_failure(serial, &o.combined()) {
                return Err(e);
            }
        Ok(o.into())
    }

    pub(crate) async fn shell_default(&self, serial: &str, cmd: &str) -> Result<AdbOutput> {
        self.shell(serial, cmd, self.inner.opts.timeout).await
    }

    /// `adb devices -l` straight from the server's socket (`host:devices-l`): never starts a
    /// server, and fails if none is running.
    pub(crate) async fn query_devices_no_start(&self) -> Result<String> {
        let port = self.inner.opts.port;
        let down = || Error::Adb(format!("no adb server is running on port {port}"));
        let mut s = tokio::time::timeout(Duration::from_millis(500), TcpStream::connect(("127.0.0.1", port)))
            .await
            .map_err(|_| down())?
            .map_err(|_| down())?;
        let io = async {
            s.write_all(b"000ehost:devices-l").await?;
            let mut head = [0u8; 8];
            s.read_exact(&mut head).await?;
            if &head[..4] != b"OKAY" {
                return Err(std::io::Error::other("the server refused the device query"));
            }
            let len = std::str::from_utf8(&head[4..])
                .ok()
                .and_then(|h| usize::from_str_radix(h, 16).ok())
                .ok_or_else(|| std::io::Error::other("bad reply from the adb server"))?;
            let mut body = vec![0u8; len];
            s.read_exact(&mut body).await?;
            Ok(String::from_utf8_lossy(&body).into_owned())
        };
        match tokio::time::timeout(self.inner.opts.timeout, io).await {
            Ok(Ok(t)) => Ok(t),
            Ok(Err(e)) => Err(Error::Adb(format!("device query to the adb server failed: {e}"))),
            Err(_) => Err(Error::Timeout { command: "host:devices-l".into(), secs: self.inner.opts.timeout.as_secs() }),
        }
    }
}

/// Map adb's complaints about the transport (not about the remote command) to errors.
pub(crate) fn classify_adb_failure(serial: &str, text: &str) -> Option<Error> {
    use crate::devices::{connection_of, offline_action_for, unauthorized_action_for};
    let low = text.to_lowercase();
    let conn = connection_of(serial);
    if low.contains("unauthorized") {
        Some(Error::DeviceNotReady {
            serial: serial.into(),
            state: "unauthorised".into(),
            action: unauthorized_action_for(conn).into(),
        })
    } else if low.contains("device offline") {
        Some(Error::DeviceNotReady {
            serial: serial.into(),
            state: "offline".into(),
            action: offline_action_for(conn).into(),
        })
    } else if (low.contains("not found") && low.starts_with("error: device")) || low.contains("no devices/emulators found") {
        Some(Error::DeviceNotFound(serial.into()))
    } else {
        None
    }
}

async fn probe_port(port: u16) -> Probe {
    let conn = tokio::time::timeout(Duration::from_millis(500), TcpStream::connect(("127.0.0.1", port))).await;
    let Ok(Ok(mut s)) = conn else { return Probe::NotRunning };
    if s.write_all(b"000chost:version").await.is_err() {
        return Probe::Foreign;
    }
    let mut buf = [0u8; 12];
    let read = tokio::time::timeout(Duration::from_millis(2000), async {
        let mut n = 0;
        while n < buf.len() {
            match s.read(&mut buf[n..]).await {
                Ok(0) | Err(_) => break,
                Ok(k) => n += k,
            }
        }
        n
    })
    .await;
    match read {
        Ok(12) if &buf[..4] == b"OKAY" && &buf[4..8] == b"0004" => {
            match std::str::from_utf8(&buf[8..12]).ok().and_then(|h| u32::from_str_radix(h, 16).ok()) {
                Some(v) => Probe::Adb(v),
                None => Probe::Foreign,
            }
        }
        _ => Probe::Foreign,
    }
}
