//! Mirror sessions: one scrcpy process per session, supervised by a task that reports events,
//! decides why the session ended, stops it reliably and restarts it in another input mode.
//!
//! * Dropping the last [`SessionHandle`] stops the session.
//! * If the host process dies, the OS kills scrcpy with it (a job object on Windows,
//!   `PR_SET_PDEATHSIG` on Linux), so no scrcpy is orphaned.

pub mod state;

use crate::adb::Adb;
use crate::error::{Error, Result};
use crate::platform::{SystemWindowProbe, WindowProbe, prepare_orphan_protection, tie_to_our_lifetime};
use crate::process::{base_command, spawn_locked};
pub use state::{IssueSeverity, Phase, ScrcpyIssue, classify_log_line};
use state::{Machine, is_window_ready_line};

use serde::{Deserialize, Serialize};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// scrcpy's default: the mouse acts as a finger and the keyboard injects key events.
    /// Smooth, but click-and-drag text selection is awkward.
    Touch,
    /// The device sees a real mouse and keyboard (UHID). Selection works as on a computer;
    /// felt slightly laggy on the HarmonyOS tablet. The computer's mouse is captured while the
    /// window is focused (left Alt or Super gives it back).
    Mouse,
}

impl InputMode {
    pub fn other(self) -> InputMode {
        match self {
            InputMode::Touch => InputMode::Mouse,
            InputMode::Mouse => InputMode::Touch,
        }
    }
}

/// Position and size of the drawable area of a window, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// scrcpy's virtual-display mode: one app in its own window, on a display the device creates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualDisplay {
    /// Package name of the app to start, for example `com.android.settings`.
    pub app: String,
    /// Display size; `None` uses the main display's size.
    pub size: Option<(u32, u32)>,
    pub dpi: Option<u32>,
    /// Resize the virtual display to follow the window (scrcpy's `--flex-display`).
    pub resizable: bool,
}

impl VirtualDisplay {
    pub fn app(package: impl Into<String>) -> VirtualDisplay {
        VirtualDisplay { app: package.into(), size: None, dpi: None, resizable: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorOptions {
    pub serial: String,
    pub input_mode: InputMode,
    /// Forward the device's audio to the computer (Android 11 or newer).
    pub audio: bool,
    /// Turn the device's own screen off while mirroring.
    pub turn_screen_off: bool,
    /// Keep the device awake while mirroring.
    pub stay_awake: bool,
    pub window_title: Option<String>,
    /// Where to put the window. `None` lets scrcpy choose.
    pub window: Option<WindowGeometry>,
    pub virtual_display: Option<VirtualDisplay>,
    /// Extra scrcpy arguments, passed through unchanged.
    pub extra_args: Vec<String>,
    /// A folder scrcpy takes its icons from instead of its own (the environment variable
    /// `SCRCPY_ICON_DIR`, which scrcpy 5.0.1 documents as "Path to the icon directory"; the older
    /// `SCRCPY_ICON_PATH` is gone). scrcpy looks inside it for two files: `scrcpy.png`, the
    /// window's icon, and `disconnected.png`, shown when the device disconnects. `None` keeps
    /// scrcpy's own. The caller makes the folder; a missing file only means scrcpy logs "Could
    /// not load icon" and shows no icon.
    #[serde(default)]
    pub icon_dir: Option<std::path::PathBuf>,
}

impl MirrorOptions {
    pub fn new(serial: impl Into<String>) -> MirrorOptions {
        MirrorOptions {
            serial: serial.into(),
            input_mode: InputMode::Touch,
            audio: true,
            turn_screen_off: false,
            stay_awake: false,
            window_title: None,
            window: None,
            virtual_display: None,
            extra_args: Vec::new(),
            icon_dir: None,
        }
    }
}

/// The scrcpy command-line arguments for a session in `mode`, with the window at `geometry`.
pub fn build_scrcpy_args(o: &MirrorOptions, mode: InputMode, geometry: Option<WindowGeometry>) -> Vec<String> {
    let mut a = vec![format!("--serial={}", o.serial)];
    if let Some(t) = &o.window_title {
        a.push(format!("--window-title={t}"));
    }
    match mode {
        InputMode::Touch => {
            a.push("--keyboard=sdk".into());
            a.push("--mouse=sdk".into());
        }
        InputMode::Mouse => {
            a.push("--keyboard=uhid".into());
            a.push("--mouse=uhid".into());
        }
    }
    if !o.audio {
        a.push("--no-audio".into());
    }
    if o.turn_screen_off {
        a.push("--turn-screen-off".into());
    }
    if o.stay_awake {
        a.push("--stay-awake".into());
    }
    if let Some(g) = geometry {
        a.push(format!("--window-x={}", g.x));
        a.push(format!("--window-y={}", g.y));
        a.push(format!("--window-width={}", g.width));
        a.push(format!("--window-height={}", g.height));
    }
    if let Some(v) = &o.virtual_display {
        let mut nd = String::from("--new-display");
        match (v.size, v.dpi) {
            (Some((w, h)), Some(d)) => nd.push_str(&format!("={w}x{h}/{d}")),
            (Some((w, h)), None) => nd.push_str(&format!("={w}x{h}")),
            (None, Some(d)) => nd.push_str(&format!("=/{d}")),
            (None, None) => {}
        }
        a.push(nd);
        a.push(format!("--start-app={}", v.app));
        if v.resizable {
            a.push("--flex-display".into());
        }
    }
    a.extend(o.extra_args.iter().cloned());
    a
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchStrategy {
    /// Overlap when that is safe, otherwise Sequential. Overlap is unsafe when the session
    /// turns the device screen off, keeps it awake, or uses a virtual display: the old
    /// process's clean-up would undo what the new one just set, or close its display.
    Auto,
    /// Start the new scrcpy first and close the old one when the new window is visible: no
    /// gap, but the two briefly share the device.
    Overlap,
    /// Close the old one, then start the new one.
    Sequential,
}

#[derive(Clone)]
pub struct SessionConfig {
    /// How long a closing scrcpy gets to exit by itself before it is killed.
    pub stop_grace: Duration,
    /// How long a restarted scrcpy gets to show its window.
    pub window_timeout: Duration,
    pub switch_strategy: SwitchStrategy,
    pub window_probe: Arc<dyn WindowProbe>,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            stop_grace: Duration::from_millis(2500),
            window_timeout: Duration::from_secs(20),
            switch_strategy: SwitchStrategy::Auto,
            window_probe: Arc::new(SystemWindowProbe),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// [`SessionHandle::stop`] was called (or the last handle was dropped).
    StoppedByCaller,
    /// The user closed the mirror window.
    WindowClosed,
    /// The device went away: cable pulled, wireless debugging off, Wi-Fi dropped.
    DeviceDisconnected,
    /// scrcpy failed before a window appeared.
    StartFailed,
    /// scrcpy failed after the window had appeared.
    Crashed,
    /// scrcpy was killed from outside.
    Killed,
    /// A mode switch closed the old window and the new one did not come up.
    SwitchFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEnd {
    pub reason: EndReason,
    pub exit_code: Option<i32>,
    /// Readable explanation, including what to do when we know.
    pub message: String,
    pub issues: Vec<ScrcpyIssue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometrySource {
    /// Read from the live window.
    Probed,
    /// The window could not be measured; the geometry the session was started with was used.
    StartOptions,
    /// Nothing known; scrcpy chose the position.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchReport {
    pub from: InputMode,
    pub to: InputMode,
    pub strategy: SwitchStrategy,
    /// From the request until the new window was visible.
    pub window_ready_ms: u64,
    /// From the request until the old scrcpy had exited.
    pub old_closed_ms: u64,
    /// From the request until both of the above had happened.
    pub total_ms: u64,
    pub geometry_requested: Option<WindowGeometry>,
    pub geometry_source: GeometrySource,
    /// The new window as measured once it was up.
    pub geometry_after: Option<WindowGeometry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum SessionEvent {
    Started { pid: u32, orphan_protection: bool },
    WindowOpened { geometry: Option<WindowGeometry>, millis_since_start: u64 },
    /// A line from scrcpy.
    Log { text: String },
    Issue(ScrcpyIssue),
    SwitchStarted { to: InputMode },
    SwitchFinished(SwitchReport),
    SwitchFailed { to: InputMode, message: String },
    Ended(SessionEnd),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStatus {
    pub phase: Phase,
    pub input_mode: InputMode,
    pub window_open: bool,
    pub pid: Option<u32>,
}

enum Command {
    Stop,
    Switch(InputMode, oneshot::Sender<Result<SwitchReport>>),
    Restart(Box<MirrorOptions>, oneshot::Sender<Result<SwitchReport>>),
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Starts mirror sessions.
#[derive(Clone)]
pub struct Mirror {
    adb: Adb,
    config: Arc<SessionConfig>,
}

impl Adb {
    /// A [`Mirror`] using this adb and the default [`SessionConfig`].
    pub fn mirror(&self) -> Mirror {
        Mirror::new(self.clone(), SessionConfig::default())
    }
}

impl Mirror {
    pub fn new(adb: Adb, config: SessionConfig) -> Mirror {
        Mirror { adb, config: Arc::new(config) }
    }

    /// Start a session. Returns once scrcpy has been launched; the window appears later
    /// (watch the events, or call [`SessionHandle::wait_for_window`]). The receiver is
    /// created before scrcpy starts, so it sees every event.
    pub async fn start(&self, opts: MirrorOptions) -> Result<(SessionHandle, broadcast::Receiver<SessionEvent>)> {
        if opts.serial.trim().is_empty() {
            return Err(Error::InvalidArgument("a device serial is required".into()));
        }
        // Server first, so scrcpy never has to start it; then a clear error for a device that
        // is unauthorised, offline or gone, instead of scrcpy's terse one.
        self.adb.ensure_server().await?;
        self.adb.require_online(&opts.serial).await?;

        let (events_tx, events_rx) = broadcast::channel(512);
        let (line_tx, line_rx) = mpsc::unbounded_channel();
        let (cmd_tx, cmd_rx) = mpsc::channel(8);
        let mode = opts.input_mode;
        let machine = Machine::new(mode);
        let geometry = opts.window;
        let cur = spawn_proc(&self.adb, &opts, mode, geometry, 1, &line_tx)?;
        let pid = cur.pid;
        let protected = cur.protected;
        let (status_tx, status_rx) = watch::channel(SessionStatus {
            phase: Phase::Starting,
            input_mode: mode,
            window_open: false,
            pid: Some(pid),
        });
        let (ended_tx, ended_rx) = watch::channel(None);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);

        let actor = Actor {
            adb: self.adb.clone(),
            config: self.config.clone(),
            opts: opts.clone(),
            machine,
            cur,
            next_gen: 2,
            line_tx,
            events: events_tx.clone(),
            status: status_tx,
            started: Instant::now(),
            last_geometry: geometry,
        };
        let _ = events_tx.send(SessionEvent::Started { pid, orphan_protection: protected });
        tokio::spawn(actor.run(line_rx, cmd_rx, ended_tx));

        let handle = SessionHandle {
            inner: Arc::new(HandleInner {
                id,
                serial: opts.serial,
                cmd_tx,
                events: events_tx,
                status: status_rx,
                ended: ended_rx,
                probe: self.config.window_probe.clone(),
            }),
        };
        Ok((handle, events_rx))
    }
}

struct HandleInner {
    id: u64,
    serial: String,
    cmd_tx: mpsc::Sender<Command>,
    events: broadcast::Sender<SessionEvent>,
    status: watch::Receiver<SessionStatus>,
    ended: watch::Receiver<Option<SessionEnd>>,
    probe: Arc<dyn WindowProbe>,
}

/// Control of one mirror session. Clone it freely; dropping the last clone stops the session.
#[derive(Clone)]
pub struct SessionHandle {
    inner: Arc<HandleInner>,
}

impl SessionHandle {
    pub fn id(&self) -> u64 {
        self.inner.id
    }
    pub fn serial(&self) -> &str {
        &self.inner.serial
    }
    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.inner.events.subscribe()
    }
    pub fn status(&self) -> SessionStatus {
        self.inner.status.borrow().clone()
    }
    /// Measure the live window now.
    pub fn window_geometry(&self) -> Option<WindowGeometry> {
        let pid = self.inner.status.borrow().pid?;
        self.inner.probe.geometry(pid)
    }

    /// Wait until the window is open. Fails with the end reason if the session ends first.
    pub async fn wait_for_window(&self, timeout: Duration) -> Result<SessionStatus> {
        let mut st = self.inner.status.clone();
        let wait = async {
            loop {
                {
                    let s = st.borrow_and_update();
                    if s.window_open {
                        return Ok(s.clone());
                    }
                    if s.phase == Phase::Ended {
                        break;
                    }
                }
                if st.changed().await.is_err() {
                    break;
                }
            }
            let end = self.wait().await;
            Err(Error::Session(end.message))
        };
        match tokio::time::timeout(timeout, wait).await {
            Ok(r) => r,
            Err(_) => Err(Error::Session(format!("no window appeared within {} s", timeout.as_secs()))),
        }
    }

    /// Wait for the session to end and say why.
    pub async fn wait(&self) -> SessionEnd {
        let mut rx = self.inner.ended.clone();
        loop {
            if let Some(e) = rx.borrow_and_update().clone() {
                return e;
            }
            if rx.changed().await.is_err() {
                return rx.borrow().clone().unwrap_or(SessionEnd {
                    reason: EndReason::Killed,
                    exit_code: None,
                    message: "The session supervisor stopped unexpectedly.".into(),
                    issues: Vec::new(),
                });
            }
        }
    }

    /// Stop the session: ask scrcpy to close, kill it if it does not within the grace period.
    /// Returns once it has exited. Safe to call more than once.
    pub async fn stop(&self) -> SessionEnd {
        let _ = self.inner.cmd_tx.send(Command::Stop).await;
        self.wait().await
    }

    /// Restart the session in `mode`, keeping the window's position and size.
    pub async fn switch_input_mode(&self, mode: InputMode) -> Result<SwitchReport> {
        let (tx, rx) = oneshot::channel();
        self.inner
            .cmd_tx
            .send(Command::Switch(mode, tx))
            .await
            .map_err(|_| Error::Session("the session has ended".into()))?;
        rx.await.map_err(|_| Error::Session("the session ended during the switch".into()))?
    }

    /// Restart the session with changed options (audio, screen off, stay awake, title, virtual
    /// display, input mode, extra arguments) by the same machinery as
    /// [`switch_input_mode`](Self::switch_input_mode): the window comes back where it is now and
    /// at its current size (the live window is measured; `options.window` is used only when it
    /// cannot be), and the old window stays until the new one is up unless that is unsafe (the
    /// old or the new options turn the device screen off, keep it awake or use a virtual display,
    /// or [`SwitchStrategy::Sequential`] is configured), in which case the old one is closed
    /// first. If the new session does not come up, an overlapped restart leaves the old one
    /// running and returns the error; a sequential one ends the session
    /// ([`EndReason::SwitchFailed`]).
    ///
    /// The device cannot change: `options.serial` must be this session's. Use
    /// [`Mirror::start`] for another device.
    pub async fn restart_with(&self, options: MirrorOptions) -> Result<SwitchReport> {
        if options.serial != self.inner.serial {
            return Err(Error::InvalidArgument(format!(
                "a session cannot change its device ({} to {}); start a new session instead",
                self.inner.serial, options.serial
            )));
        }
        let (tx, rx) = oneshot::channel();
        self.inner
            .cmd_tx
            .send(Command::Restart(Box::new(options), tx))
            .await
            .map_err(|_| Error::Session("the session has ended".into()))?;
        rx.await.map_err(|_| Error::Session("the session ended during the restart".into()))?
    }

    /// Raise the mirror window above other windows, restoring it if it was minimised, and give
    /// it the keyboard focus. Returns whether that worked: false when there is no window (not
    /// open yet, or the session ended) or the platform cannot do it (only Windows can). Windows
    /// may refuse to take the focus from the foreground application; the call then falls back
    /// to joining its input queue, and still reports false if that fails too.
    pub fn bring_to_front(&self) -> bool {
        let st = self.inner.status.borrow().clone();
        match st.pid {
            Some(pid) if st.window_open => self.inner.probe.bring_to_front(pid),
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------------------
// The supervisor
// ---------------------------------------------------------------------------------------

struct Proc {
    generation: u32,
    child: Child,
    pid: u32,
    protected: bool,
    issues: Vec<ScrcpyIssue>,
    ready_line: bool,
    readers: Vec<JoinHandle<()>>,
}

fn spawn_proc(
    adb: &Adb,
    opts: &MirrorOptions,
    mode: InputMode,
    geometry: Option<WindowGeometry>,
    generation: u32,
    line_tx: &mpsc::UnboundedSender<(u32, String)>,
) -> Result<Proc> {
    let args = build_scrcpy_args(opts, mode, geometry);
    let mut cmd = base_command(&adb.bundle().scrcpy);
    cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    for (k, v) in adb.scrcpy_env() {
        cmd.env(k, v);
    }
    if let Some(dir) = &opts.icon_dir {
        cmd.env("SCRCPY_ICON_DIR", dir);
    }
    prepare_orphan_protection(&mut cmd);
    let mut child = spawn_locked(&mut cmd).map_err(|e| {
        Error::ScrcpyStart(format!("could not run {}: {e}", adb.bundle().scrcpy.display()))
    })?;
    let protected = tie_to_our_lifetime(&child);
    let pid = child.id().ok_or_else(|| Error::ScrcpyStart("scrcpy exited immediately".into()))?;
    let mut readers = Vec::new();
    if let Some(o) = child.stdout.take() {
        readers.push(spawn_line_reader(o, generation, line_tx.clone()));
    }
    if let Some(e) = child.stderr.take() {
        readers.push(spawn_line_reader(e, generation, line_tx.clone()));
    }
    Ok(Proc { generation, child, pid, protected, issues: Vec::new(), ready_line: false, readers })
}

fn spawn_line_reader<R>(r: R, generation: u32, tx: mpsc::UnboundedSender<(u32, String)>) -> JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut br = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match br.read_until(b'\n', &mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                    if !line.is_empty() && tx.send((generation, line)).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

/// Ask `p` to close, kill it after `grace`, and wait for it. Returns its exit code.
async fn terminate(p: &mut Proc, grace: Duration, probe: &dyn WindowProbe) -> Option<i32> {
    let code = match p.child.try_wait() {
        Ok(Some(st)) => st.code(),
        _ => {
            probe.request_close(p.pid);
            match tokio::time::timeout(grace, p.child.wait()).await {
                Ok(Ok(st)) => st.code(),
                _ => {
                    let _ = p.child.kill().await;
                    p.child.wait().await.ok().and_then(|s| s.code())
                }
            }
        }
    };
    retire_readers(p).await;
    code
}

/// After the process is gone, let the readers drain briefly and then cancel them (a
/// grandchild may hold the pipe open).
async fn retire_readers(p: &mut Proc) {
    let handles: Vec<_> = std::mem::take(&mut p.readers);
    let aborts: Vec<_> = handles.iter().map(|h| h.abort_handle()).collect();
    let _ = tokio::time::timeout(Duration::from_millis(300), async {
        for h in handles {
            let _ = h.await;
        }
    })
    .await;
    for a in aborts {
        a.abort();
    }
}

enum NewWait {
    Ready,
    NewExited(Option<i32>),
    OldExited(Option<i32>),
    Stop,
    Timeout,
}

struct Actor {
    adb: Adb,
    config: Arc<SessionConfig>,
    opts: MirrorOptions,
    machine: Machine,
    cur: Proc,
    next_gen: u32,
    line_tx: mpsc::UnboundedSender<(u32, String)>,
    events: broadcast::Sender<SessionEvent>,
    status: watch::Sender<SessionStatus>,
    started: Instant,
    last_geometry: Option<WindowGeometry>,
}

impl Actor {
    fn emit(&self, e: SessionEvent) {
        let _ = self.events.send(e);
    }

    fn publish(&self) {
        let st = SessionStatus {
            phase: self.machine.phase(),
            input_mode: self.machine.mode(),
            window_open: self.machine.window_open(),
            pid: if self.machine.phase() == Phase::Ended { None } else { Some(self.cur.pid) },
        };
        self.status.send_if_modified(|s| {
            if *s != st {
                *s = st;
                true
            } else {
                false
            }
        });
    }

    fn probe_arc(&self) -> Arc<dyn WindowProbe> {
        self.config.window_probe.clone()
    }

    fn probe(&self) -> &dyn WindowProbe {
        self.config.window_probe.as_ref()
    }

    fn on_window_opened(&mut self) {
        if self.machine.window_opened() {
            let geometry = self.probe().geometry(self.cur.pid);
            if geometry.is_some() {
                self.last_geometry = geometry;
            }
            self.emit(SessionEvent::WindowOpened {
                geometry,
                millis_since_start: self.started.elapsed().as_millis() as u64,
            });
            self.publish();
        }
    }

    fn on_line(&mut self, generation: u32, line: String, pending: Option<&mut Proc>) {
        if generation == self.cur.generation {
            self.emit(SessionEvent::Log { text: line.clone() });
            if let Some(issue) = classify_log_line(&line)
                && self.machine.add_issue(issue.clone()) {
                    self.emit(SessionEvent::Issue(issue));
                }
            // Platforms where the window cannot be measured rely on scrcpy's own log line.
            if !self.probe().supported() && is_window_ready_line(&line) {
                self.on_window_opened();
            }
        } else if let Some(p) = pending.filter(|p| p.generation == generation) {
            self.emit(SessionEvent::Log { text: line.clone() });
            if let Some(issue) = classify_log_line(&line)
                && !p.issues.iter().any(|i| i.message == issue.message) {
                    p.issues.push(issue);
                }
            if is_window_ready_line(&line) {
                p.ready_line = true;
            }
        }
    }

    async fn run(
        mut self,
        mut line_rx: mpsc::UnboundedReceiver<(u32, String)>,
        mut cmd_rx: mpsc::Receiver<Command>,
        ended_tx: watch::Sender<Option<SessionEnd>>,
    ) {
        let mut poll = tokio::time::interval(Duration::from_millis(40));
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let end = loop {
            tokio::select! {
                st = self.cur.child.wait() => {
                    let code = st.ok().and_then(|s| s.code());
                    // Drain what scrcpy printed just before exiting so the reason is complete.
                    retire_readers(&mut self.cur).await;
                    while let Ok((g, l)) = line_rx.try_recv() {
                        self.on_line(g, l, None);
                    }
                    break self.machine.process_exited(code);
                }
                Some((g, l)) = line_rx.recv() => self.on_line(g, l, None),
                cmd = cmd_rx.recv() => match cmd {
                    // None: every handle was dropped, which also means stop.
                    Some(Command::Stop) | None => {
                        if self.machine.request_stop() {
                            self.publish();
                        }
                        let code = { let p = self.probe_arc(); terminate(&mut self.cur, self.config.stop_grace, p.as_ref()).await };
                        while let Ok((g, l)) = line_rx.try_recv() {
                            self.on_line(g, l, None);
                        }
                        break self.machine.process_exited(code);
                    }
                    Some(Command::Switch(to, reply)) => {
                        let refusal = self.machine.begin_switch(to).err();
                        let mut opts = self.opts.clone();
                        opts.input_mode = to;
                        if let Some(end) = self.restart(opts, "Switching input mode", refusal, reply, &mut line_rx, &mut cmd_rx).await {
                            break end;
                        }
                    }
                    Some(Command::Restart(opts, reply)) => {
                        let refusal = self.machine.begin_restart().err();
                        if let Some(end) = self.restart(*opts, "Restarting the session", refusal, reply, &mut line_rx, &mut cmd_rx).await {
                            break end;
                        }
                    }
                },
                _ = poll.tick(), if !self.machine.window_open() => {
                    if self.probe().supported() && self.probe().has_visible_window(self.cur.pid) {
                        self.on_window_opened();
                    }
                }
            }
        };
        self.publish();
        self.emit(SessionEvent::Ended(end.clone()));
        let _ = ended_tx.send(Some(end));
    }

    /// Runs a switch or restart that the caller asked for (`refusal`: the state machine's
    /// answer to the request) and answers it. Returns the end of the session if it is over.
    async fn restart(
        &mut self,
        new_opts: MirrorOptions,
        what: &str,
        refusal: Option<state::SwitchRefusal>,
        reply: oneshot::Sender<Result<SwitchReport>>,
        line_rx: &mut mpsc::UnboundedReceiver<(u32, String)>,
        cmd_rx: &mut mpsc::Receiver<Command>,
    ) -> Option<SessionEnd> {
        if let Some(refusal) = refusal {
            let _ = reply.send(Err(Error::Session(refusal.to_string())));
            return None;
        }
        let to = new_opts.input_mode;
        self.publish();
        match self.do_switch(new_opts, what, line_rx, cmd_rx).await {
            SwitchResult::Done(report) => {
                self.publish();
                self.emit(SessionEvent::SwitchFinished(report.clone()));
                let _ = reply.send(Ok(report));
                None
            }
            SwitchResult::Failed(msg) => {
                self.machine.switch_failed();
                self.publish();
                self.emit(SessionEvent::SwitchFailed { to, message: msg.clone() });
                let _ = reply.send(Err(Error::Session(msg)));
                None
            }
            SwitchResult::Ended(end, msg) => {
                self.emit(SessionEvent::SwitchFailed { to, message: msg.clone() });
                let _ = reply.send(Err(Error::Session(msg)));
                Some(end)
            }
        }
    }

    /// Whether the old and the new process may run side by side. They may not when either set
    /// of options turns the device screen off, keeps it awake or uses a virtual display: the
    /// old process's clean-up would undo what the new one just set, or close its display.
    fn resolve_strategy(&self, new_opts: &MirrorOptions) -> SwitchStrategy {
        let touches_device = |o: &MirrorOptions| o.turn_screen_off || o.stay_awake || o.virtual_display.is_some();
        match self.config.switch_strategy {
            SwitchStrategy::Auto => {
                if touches_device(&self.opts) || touches_device(new_opts) {
                    SwitchStrategy::Sequential
                } else {
                    SwitchStrategy::Overlap
                }
            }
            s => s,
        }
    }

    async fn do_switch(
        &mut self,
        new_opts: MirrorOptions,
        what: &str,
        line_rx: &mut mpsc::UnboundedReceiver<(u32, String)>,
        cmd_rx: &mut mpsc::Receiver<Command>,
    ) -> SwitchResult {
        let to = new_opts.input_mode;
        let t0 = Instant::now();
        let from = self.machine.mode();
        let strategy = self.resolve_strategy(&new_opts);
        let probed = self.probe().geometry(self.cur.pid);
        let (geometry, geometry_source) = match (probed, self.last_geometry.or(self.opts.window)) {
            (Some(g), _) => (Some(g), GeometrySource::Probed),
            (None, Some(g)) => (Some(g), GeometrySource::StartOptions),
            (None, None) => (None, GeometrySource::None),
        };
        self.emit(SessionEvent::SwitchStarted { to });

        let generation = self.next_gen;
        self.next_gen += 1;
        let grace = self.config.stop_grace;
        let mut old_closed_ms = 0u64;

        if strategy == SwitchStrategy::Sequential {
            let code = { let p = self.probe_arc(); terminate(&mut self.cur, grace, p.as_ref()).await };
            old_closed_ms = t0.elapsed().as_millis() as u64;
            // The old session is over whatever happens next.
            let _ = code;
        }

        let mut new = match spawn_proc(&self.adb, &new_opts, to, geometry, generation, &self.line_tx) {
            Ok(p) => p,
            Err(e) => {
                let msg = format!("could not restart scrcpy: {e}");
                return if strategy == SwitchStrategy::Sequential {
                    SwitchResult::Ended(self.machine.switch_failed_fatally(what, &msg), msg)
                } else {
                    SwitchResult::Failed(msg)
                };
            }
        };

        let watch_old = strategy == SwitchStrategy::Overlap;
        let wait = self.wait_new_window(&mut new, watch_old, line_rx, cmd_rx).await;
        match wait {
            NewWait::Ready => {
                let window_ready_ms = t0.elapsed().as_millis() as u64;
                if watch_old {
                    { let p = self.probe_arc(); terminate(&mut self.cur, grace, p.as_ref()).await };
                    old_closed_ms = t0.elapsed().as_millis() as u64;
                }
                self.cur = new;
                self.opts = new_opts;
                for i in std::mem::take(&mut self.cur.issues) {
                    if self.machine.add_issue(i.clone()) {
                        self.emit(SessionEvent::Issue(i));
                    }
                }
                self.machine.switch_succeeded(to);
                let after = self.probe().geometry(self.cur.pid);
                if after.is_some() {
                    self.last_geometry = after;
                }
                SwitchResult::Done(SwitchReport {
                    from,
                    to,
                    strategy,
                    window_ready_ms,
                    old_closed_ms,
                    total_ms: t0.elapsed().as_millis() as u64,
                    geometry_requested: geometry,
                    geometry_source,
                    geometry_after: after,
                })
            }
            NewWait::NewExited(code) => {
                retire_readers(&mut new).await;
                let detail = new
                    .issues
                    .iter()
                    .rev()
                    .find(|i| i.severity == IssueSeverity::Error)
                    .map(|i| i.message.clone())
                    .unwrap_or_else(|| format!("scrcpy exited with code {}", code.map_or("?".into(), |c| c.to_string())));
                let msg = format!("the new session did not start: {detail}");
                if strategy == SwitchStrategy::Sequential {
                    SwitchResult::Ended(self.machine.switch_failed_fatally(what, &msg), msg)
                } else {
                    SwitchResult::Failed(msg)
                }
            }
            NewWait::Timeout => {
                terminate(&mut new, grace, self.probe()).await;
                let msg = format!("the new window did not appear within {} s", self.config.window_timeout.as_secs());
                if strategy == SwitchStrategy::Sequential {
                    SwitchResult::Ended(self.machine.switch_failed_fatally(what, &msg), msg)
                } else {
                    SwitchResult::Failed(msg)
                }
            }
            NewWait::OldExited(code) => {
                // The user closed the old window during an overlapped switch.
                terminate(&mut new, grace, self.probe()).await;
                retire_readers(&mut self.cur).await;
                let end = self.machine.process_exited(code);
                SwitchResult::Ended(end, "the session ended during the switch".into())
            }
            NewWait::Stop => {
                terminate(&mut new, grace, self.probe()).await;
                self.machine.request_stop();
                let code = if watch_old { { let p = self.probe_arc(); terminate(&mut self.cur, grace, p.as_ref()).await } } else { None };
                let end = self.machine.process_exited(code);
                SwitchResult::Ended(end, "the session was stopped during the switch".into())
            }
        }
    }

    async fn wait_new_window(
        &mut self,
        new: &mut Proc,
        watch_old: bool,
        line_rx: &mut mpsc::UnboundedReceiver<(u32, String)>,
        cmd_rx: &mut mpsc::Receiver<Command>,
    ) -> NewWait {
        let deadline = tokio::time::Instant::now() + self.config.window_timeout;
        let mut poll = tokio::time::interval(Duration::from_millis(25));
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let supported = self.probe().supported();
        loop {
            tokio::select! {
                st = new.child.wait() => return NewWait::NewExited(st.ok().and_then(|s| s.code())),
                st = self.cur.child.wait(), if watch_old => return NewWait::OldExited(st.ok().and_then(|s| s.code())),
                Some((g, l)) = line_rx.recv() => {
                    self.on_line(g, l, Some(new));
                    if !supported && new.ready_line {
                        return NewWait::Ready;
                    }
                }
                cmd = cmd_rx.recv() => match cmd {
                    Some(Command::Stop) | None => return NewWait::Stop,
                    Some(Command::Switch(_, reply)) | Some(Command::Restart(_, reply)) => {
                        let _ = reply.send(Err(Error::Session("a mode switch or restart is already in progress".into())));
                    }
                },
                _ = poll.tick() => {
                    if supported && self.probe().has_visible_window(new.pid) {
                        return NewWait::Ready;
                    }
                }
                _ = tokio::time::sleep_until(deadline) => return NewWait::Timeout,
            }
        }
    }
}

enum SwitchResult {
    Done(SwitchReport),
    /// The switch did not happen; the old session continues.
    Failed(String),
    /// The session is over.
    Ended(SessionEnd, String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o() -> MirrorOptions {
        MirrorOptions::new("SER")
    }

    #[test]
    fn default_args_are_touch_mode() {
        let a = build_scrcpy_args(&o(), InputMode::Touch, None);
        assert_eq!(a, vec!["--serial=SER", "--keyboard=sdk", "--mouse=sdk"]);
    }

    #[test]
    fn mouse_mode_uses_uhid_for_both() {
        let a = build_scrcpy_args(&o(), InputMode::Mouse, None);
        assert!(a.contains(&"--keyboard=uhid".to_string()) && a.contains(&"--mouse=uhid".to_string()));
        assert!(!a.iter().any(|x| x.ends_with("=sdk")));
    }

    #[test]
    fn every_option_maps_to_a_flag() {
        let mut opts = o();
        opts.audio = false;
        opts.turn_screen_off = true;
        opts.stay_awake = true;
        opts.window_title = Some("AxiHub - Phone".into());
        opts.virtual_display = Some(VirtualDisplay { app: "com.android.settings".into(), size: Some((1280, 800)), dpi: Some(240), resizable: true });
        opts.extra_args = vec!["--max-fps=30".into()];
        let g = WindowGeometry { x: -20, y: 40, width: 300, height: 650 };
        let a = build_scrcpy_args(&opts, InputMode::Touch, Some(g));
        for want in [
            "--serial=SER",
            "--window-title=AxiHub - Phone",
            "--no-audio",
            "--turn-screen-off",
            "--stay-awake",
            "--window-x=-20",
            "--window-y=40",
            "--window-width=300",
            "--window-height=650",
            "--new-display=1280x800/240",
            "--start-app=com.android.settings",
            "--flex-display",
            "--max-fps=30",
        ] {
            assert!(a.contains(&want.to_string()), "missing {want} in {a:?}");
        }
        // Extra arguments come last so the caller can override.
        assert_eq!(a.last().unwrap(), "--max-fps=30");
    }

    #[test]
    fn virtual_display_variants() {
        let mut opts = o();
        opts.virtual_display = Some(VirtualDisplay::app("a.b"));
        assert!(build_scrcpy_args(&opts, InputMode::Touch, None).contains(&"--new-display".to_string()));
        opts.virtual_display = Some(VirtualDisplay { app: "a.b".into(), size: None, dpi: Some(200), resizable: false });
        let a = build_scrcpy_args(&opts, InputMode::Touch, None);
        assert!(a.contains(&"--new-display=/200".to_string()));
        assert!(!a.contains(&"--flex-display".to_string()));
    }
}
