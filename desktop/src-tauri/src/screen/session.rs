//! Mirror sessions: one per paired device, in scrcpy's own window titled with the device's name.
//! The library supervises scrcpy; this keeps the UI's view of each session, remembers the input
//! mode and window placement per device, and restarts a session to apply a changed option
//! (the library's `restart_with`: the old window stays until the new one is up).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axihub_devicetools::{EndReason, InputMode, MirrorOptions, Phase, SessionEvent, SessionHandle, SwitchReport, WindowGeometry};
use tokio::sync::broadcast::{self, error::RecvError};

use super::view::{EndView, NoticeKind, SessionView};
use super::{logic, win, Inner, Reply, ScreenError, Slot};

/// How often the open window is measured, so its placement can be remembered.
const MEASURE_EVERY: Duration = Duration::from_secs(2);

fn now() -> i64 {
    crate::phase2::now_ms()
}

/// AxiHub's icon as scrcpy's window icon (256 x 256, the size scrcpy's own is).
const WINDOW_ICON: &[u8] = include_bytes!("../../icons/128x128@2x.png");

/// Makes the folder scrcpy takes its icons from (`SCRCPY_ICON_DIR`; scrcpy 5.0.1 looks there for
/// `scrcpy.png`, the window icon, and `disconnected.png`, shown when the device disconnects).
/// `scrcpy.png` is AxiHub's icon; `disconnected.png` is copied from the tool bundle so that picture
/// stays scrcpy's own. Only files that differ are written. Fails if the window icon cannot be written.
fn prepare_icon_dir(dir: &Path, window_icon: &[u8], bundle_dir: Option<&Path>) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join("scrcpy.png");
    if std::fs::read(&target).ok().as_deref() != Some(window_icon) {
        std::fs::write(&target, window_icon)?;
    }
    if let Some(from) = bundle_dir.map(|b| b.join("disconnected.png")) {
        if let Ok(bytes) = std::fs::read(&from) {
            let to = dir.join("disconnected.png");
            if std::fs::read(&to).ok().as_deref() != Some(bytes.as_slice()) {
                // Not fatal: scrcpy logs that it could not load that icon and carries on.
                let _ = std::fs::write(&to, bytes);
            }
        }
    }
    Ok(())
}

/// A saved placement is used only if enough of it is on a screen that is there now.
fn usable_placement(g: Option<WindowGeometry>) -> Option<WindowGeometry> {
    let g = g?;
    let screens = win::screens();
    (screens.is_empty() || logic::placement_visible((g.x, g.y, g.width, g.height), &screens)).then_some(g)
}

impl Inner {
    fn session_handle(&self, device_id: &str) -> Option<SessionHandle> {
        self.model.lock().unwrap().sessions.get(device_id).map(|s| s.handle.clone())
    }

    /// The icon folder to give scrcpy, made on demand. `None` (scrcpy keeps its own icon) when it
    /// cannot be made.
    fn icon_dir(&self) -> Option<PathBuf> {
        let dir = self.tools_dir.with_file_name("mirror-icons");
        let bundle_dir = self.model.lock().unwrap().bundle.as_ref().map(|b| b.dir.clone());
        match prepare_icon_dir(&dir, WINDOW_ICON, bundle_dir.as_deref()) {
            Ok(()) => Some(dir),
            Err(e) => {
                crate::phase2::report(&self.app, "screen", format!("could not prepare the mirror window's icon: {e}"));
                None
            }
        }
    }

    /// The options for a mirror session of this device (a new one, or the new options of a restart).
    fn mirror_options(&self, device_id: &str, serial: String, mode: InputMode, audio: bool, turn_screen_off: bool, window: Option<WindowGeometry>) -> MirrorOptions {
        let mut opts = MirrorOptions::new(serial);
        opts.input_mode = mode;
        opts.audio = audio;
        opts.turn_screen_off = turn_screen_off;
        opts.window_title = Some(self.device_name(device_id));
        opts.window = window;
        opts.icon_dir = self.icon_dir();
        opts
    }

    fn device_name(&self, device_id: &str) -> String {
        if let Some(serial) = super::test_serial(device_id) {
            return format!("AxiHub test - {serial}");
        }
        crate::hub::current(&self.app)
            .and_then(|h| h.list_paired().into_iter().find(|p| p.id == device_id).map(|p| p.name))
            .unwrap_or_else(|| "Android device".into())
    }

    /// Opens the device's screen. If it is already open, its window comes to the front.
    pub(crate) async fn start_mirror(self: &Arc<Self>, device_id: &str) -> Reply<()> {
        if let Some(h) = self.session_handle(device_id) {
            if h.status().phase != Phase::Ended {
                if let Some(pid) = h.status().pid {
                    win::bring_to_front(pid);
                }
                return Ok(());
            }
        }
        let (adb, serial) = self.online_serial(device_id)?;
        let mem = self.model.lock().unwrap().prefs.devices.get(device_id).cloned().unwrap_or_default();
        self.launch(device_id, adb, serial, mem.input_mode(), mem.audio(), mem.turn_screen_off(), usable_placement(mem.window)).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn launch(
        self: &Arc<Self>,
        device_id: &str,
        adb: axihub_devicetools::Adb,
        serial: String,
        mode: InputMode,
        audio: bool,
        turn_screen_off: bool,
        window: Option<WindowGeometry>,
    ) -> Reply<()> {
        let opts = self.mirror_options(device_id, serial, mode, audio, turn_screen_off, window);
        self.model.lock().unwrap().last_end.remove(device_id);
        let (handle, rx) = match adb.mirror().start(opts).await {
            Ok(x) => x,
            Err(e) => {
                let err: ScreenError = e.into();
                self.model.lock().unwrap().last_end.insert(
                    device_id.to_string(),
                    EndView { reason: EndReason::StartFailed, message: err.message.clone(), at: now() },
                );
                self.emit();
                return Err(err);
            }
        };
        let view = SessionView {
            id: handle.id(),
            phase: Phase::Starting,
            input_mode: mode,
            window_open: false,
            audio,
            turn_screen_off,
            switching_to: None,
            restarting: false,
            issues: Vec::new(),
            started_at: now(),
        };
        self.model.lock().unwrap().sessions.insert(device_id.to_string(), Slot { handle: handle.clone(), view });
        self.emit();
        let inner = self.clone();
        let id = device_id.to_string();
        tauri::async_runtime::spawn(async move { inner.follow(id, handle, rx).await });
        Ok(())
    }

    /// Changes the session's view, if it is still the session with this ID.
    fn update_session(&self, device_id: &str, session_id: u64, f: impl FnOnce(&mut SessionView)) {
        {
            let mut m = self.model.lock().unwrap();
            match m.sessions.get_mut(device_id) {
                Some(slot) if slot.view.id == session_id => f(&mut slot.view),
                _ => return,
            }
        }
        self.emit();
    }

    fn remember_window(&self, device_id: &str, g: WindowGeometry, save: bool) {
        let changed = {
            let mut m = self.model.lock().unwrap();
            let entry = m.prefs.devices.entry(device_id.to_string()).or_default();
            let changed = entry.window != Some(g);
            entry.window = Some(g);
            changed.then(|| m.prefs.clone())
        };
        if save {
            if let Some(p) = changed {
                self.save_prefs(&p);
            }
        }
    }

    /// Follows one session's events until it ends.
    async fn follow(self: Arc<Self>, device_id: String, handle: SessionHandle, mut rx: broadcast::Receiver<axihub_devicetools::SessionEvent>) {
        let sid = handle.id();
        let mut measure = tokio::time::interval(MEASURE_EVERY);
        measure.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let end = loop {
            tokio::select! {
                ev = rx.recv() => match ev {
                    Ok(SessionEvent::WindowOpened { geometry, .. }) => {
                        self.update_session(&device_id, sid, |v| {
                            v.window_open = true;
                            if v.phase == Phase::Starting {
                                v.phase = Phase::Running;
                            }
                        });
                        if let Some(g) = geometry {
                            self.remember_window(&device_id, g, true);
                        }
                    }
                    Ok(SessionEvent::Issue(issue)) => self.update_session(&device_id, sid, |v| {
                        if !v.issues.iter().any(|i| i.message == issue.message) {
                            v.issues.push(issue);
                        }
                    }),
                    Ok(SessionEvent::SwitchStarted { to }) => self.update_session(&device_id, sid, |v| {
                        v.switching_to = Some(to);
                        v.phase = Phase::Switching;
                    }),
                    Ok(SessionEvent::SwitchFinished(report)) => {
                        self.update_session(&device_id, sid, |v| {
                            v.switching_to = None;
                            v.input_mode = report.to;
                            v.phase = Phase::Running;
                            v.window_open = true;
                        });
                        if let Some(g) = report.geometry_after {
                            self.remember_window(&device_id, g, true);
                        }
                    }
                    Ok(SessionEvent::SwitchFailed { .. }) => self.update_session(&device_id, sid, |v| {
                        v.switching_to = None;
                        v.phase = handle.status().phase;
                    }),
                    Ok(SessionEvent::Ended(end)) => break end,
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => {
                        let st = handle.status();
                        self.update_session(&device_id, sid, |v| {
                            v.phase = st.phase;
                            v.input_mode = st.input_mode;
                            v.window_open = st.window_open;
                        });
                    }
                    Err(RecvError::Closed) => break handle.wait().await,
                },
                _ = measure.tick() => {
                    if handle.status().window_open {
                        if let Some(g) = handle.window_geometry() {
                            self.remember_window(&device_id, g, false);
                        }
                    }
                }
            }
        };

        let restarting = {
            let mut m = self.model.lock().unwrap();
            let restarting = match m.sessions.get(&device_id) {
                Some(slot) if slot.view.id == sid => {
                    m.sessions.remove(&device_id);
                    false
                }
                // A newer session took its place.
                _ => true,
            };
            if !restarting {
                m.last_end.insert(device_id.clone(), EndView { reason: end.reason, message: end.message.clone(), at: now() });
            }
            restarting
        };
        let prefs = self.model.lock().unwrap().prefs.clone();
        self.save_prefs(&prefs);
        self.emit();
        let news = !matches!(end.reason, EndReason::StoppedByCaller | EndReason::WindowClosed);
        if !restarting && news {
            self.notice(NoticeKind::SessionEnded, &device_id, end.message);
        }
    }

    pub(crate) async fn stop_mirror(self: &Arc<Self>, device_id: &str) -> Reply<()> {
        let Some(h) = self.session_handle(device_id) else { return Ok(()) };
        if let Some(g) = h.window_geometry() {
            self.remember_window(device_id, g, true);
        }
        h.stop().await;
        Ok(())
    }

    /// Remembers the mode, and switches an open session to it (scrcpy restarts in place).
    pub(crate) async fn set_input_mode(self: &Arc<Self>, device_id: &str, mode: InputMode) -> Reply<Option<SwitchReport>> {
        let previous = self.with_prefs(|p| {
            let entry = p.devices.entry(device_id.to_string()).or_default();
            let prev = entry.input_mode;
            entry.input_mode = Some(mode);
            prev
        });
        let Some(h) = self.session_handle(device_id) else { return Ok(None) };
        let st = h.status();
        if st.phase == Phase::Ended || st.input_mode == mode {
            return Ok(None);
        }
        match h.switch_input_mode(mode).await {
            Ok(report) => Ok(Some(report)),
            Err(e) => {
                // The session (if it lives on) is still in its old mode; so is the choice.
                self.with_prefs(|p| {
                    if let Some(entry) = p.devices.get_mut(device_id) {
                        entry.input_mode = previous;
                    }
                });
                self.emit();
                Err(e.into())
            }
        }
    }

    /// Remembers sound and screen-off, and restarts an open session to apply them through the
    /// library's `restart_with`: the window comes back where it was, and the old one stays until
    /// the new one is up (unless the options turn the screen off, which closes it first).
    pub(crate) async fn set_mirror_options(self: &Arc<Self>, device_id: &str, audio: Option<bool>, turn_screen_off: Option<bool>) -> Reply<()> {
        let (previous_audio, previous_screen_off) = self.with_prefs(|p| {
            let entry = p.devices.entry(device_id.to_string()).or_default();
            let before = (entry.audio, entry.turn_screen_off);
            if let Some(a) = audio {
                entry.audio = Some(a);
            }
            if let Some(s) = turn_screen_off {
                entry.turn_screen_off = Some(s);
            }
            before
        });
        let target = {
            let mut m = self.model.lock().unwrap();
            match m.sessions.get_mut(device_id) {
                Some(slot) if slot.handle.status().phase != Phase::Ended => {
                    let differs = audio.is_some_and(|a| a != slot.view.audio) || turn_screen_off.is_some_and(|s| s != slot.view.turn_screen_off);
                    if differs {
                        slot.view.restarting = true;
                        Some((slot.handle.clone(), slot.view.id, slot.view.input_mode))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        self.emit();
        let Some((handle, session_id, mode)) = target else { return Ok(()) };
        let mem = self.model.lock().unwrap().prefs.devices.get(device_id).cloned().unwrap_or_default();
        let (audio_now, screen_off_now) = (mem.audio(), mem.turn_screen_off());
        // The session's own device: the matched adb serial may be another one by now (cable and Wi-Fi).
        let opts = self.mirror_options(device_id, handle.serial().to_string(), mode, audio_now, screen_off_now, handle.window_geometry().or(usable_placement(mem.window)));
        let result = handle.restart_with(opts).await;
        let alive = handle.status().phase != Phase::Ended;
        self.update_session(device_id, session_id, |v| {
            v.restarting = false;
            if result.is_ok() {
                v.audio = audio_now;
                v.turn_screen_off = screen_off_now;
            }
        });
        match result {
            Ok(report) => {
                if let Some(g) = report.geometry_after {
                    self.remember_window(device_id, g, true);
                }
                Ok(())
            }
            Err(e) => {
                if alive {
                    // The session lives on with its old options; so does the choice.
                    self.with_prefs(|p| {
                        if let Some(entry) = p.devices.get_mut(device_id) {
                            entry.audio = previous_audio;
                            entry.turn_screen_off = previous_screen_off;
                        }
                    });
                }
                self.emit();
                Err(e.into())
            }
        }
    }

    /// Brings the mirror window to the front.
    pub(crate) fn show_window(&self, device_id: &str) -> Reply<()> {
        let h = self.session_handle(device_id).ok_or_else(|| ScreenError::new("not_found", "The screen is not open."))?;
        let pid = h.status().pid.ok_or_else(|| ScreenError::new("not_found", "The screen is not open."))?;
        if win::bring_to_front(pid) {
            Ok(())
        } else {
            Err(ScreenError::new("not_found", "The mirror window could not be found. It may still be opening."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axihub-icon-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_icon_folder_holds_our_icon_and_scrcpys_disconnected_picture() {
        let root = scratch("both");
        let bundle = root.join("bundle");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("disconnected.png"), b"scrcpy-disconnected").unwrap();
        let dir = root.join("icons");
        prepare_icon_dir(&dir, b"axihub-icon", Some(&bundle)).unwrap();
        assert_eq!(std::fs::read(dir.join("scrcpy.png")).unwrap(), b"axihub-icon");
        assert_eq!(std::fs::read(dir.join("disconnected.png")).unwrap(), b"scrcpy-disconnected");
        // Again with a newer icon: replaced; the bundle's file is not touched.
        prepare_icon_dir(&dir, b"axihub-icon-2", Some(&bundle)).unwrap();
        assert_eq!(std::fs::read(dir.join("scrcpy.png")).unwrap(), b"axihub-icon-2");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_bundle_without_the_disconnected_picture_is_not_an_error() {
        let root = scratch("nobundle");
        let dir = root.join("icons");
        prepare_icon_dir(&dir, b"x", Some(&root.join("missing"))).unwrap();
        prepare_icon_dir(&dir, b"x", None).unwrap();
        assert!(dir.join("scrcpy.png").exists() && !dir.join("disconnected.png").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_embedded_icon_is_a_256_pixel_png() {
        assert_eq!(&WINDOW_ICON[..8], b"\x89PNG\r\n\x1a\n");
        let (w, h) = (u32::from_be_bytes(WINDOW_ICON[16..20].try_into().unwrap()), u32::from_be_bytes(WINDOW_ICON[20..24].try_into().unwrap()));
        assert_eq!((w, h), (256, 256));
    }
}
