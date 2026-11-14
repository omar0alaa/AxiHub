//! The session state machine and scrcpy log interpretation. Pure code: no processes, no
//! clocks, so every transition can be tested directly.

use super::{InputMode, SessionEnd, EndReason};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// scrcpy was started; no window yet.
    Starting,
    /// scrcpy is running (the window may or may not be up yet, see `window_open`).
    Running,
    /// Restarting in the other input mode.
    Switching,
    /// A stop was requested; waiting for scrcpy to exit.
    Stopping,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    /// Something went wrong but scrcpy carries on.
    Warning,
    /// Something went wrong that stops or will stop the session.
    Error,
}

/// A problem scrcpy reported, in readable form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrcpyIssue {
    pub severity: IssueSeverity,
    /// What happened, in plain words.
    pub message: String,
    /// What to do about it, when we know.
    pub hint: Option<String>,
    /// The line scrcpy printed.
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchRefusal {
    NotRunning,
    AlreadyInMode,
    InProgress,
}

impl std::fmt::Display for SwitchRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SwitchRefusal::NotRunning => f.write_str("the session is not running"),
            SwitchRefusal::AlreadyInMode => f.write_str("the session is already in that input mode"),
            SwitchRefusal::InProgress => f.write_str("a mode switch or restart is already in progress"),
        }
    }
}

#[derive(Debug)]
pub struct Machine {
    phase: Phase,
    mode: InputMode,
    window_open: bool,
    stop_requested: bool,
    issues: Vec<ScrcpyIssue>,
}

impl Machine {
    pub fn new(mode: InputMode) -> Machine {
        Machine { phase: Phase::Starting, mode, window_open: false, stop_requested: false, issues: Vec::new() }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn mode(&self) -> InputMode {
        self.mode
    }
    pub fn window_open(&self) -> bool {
        self.window_open
    }
    pub fn issues(&self) -> &[ScrcpyIssue] {
        &self.issues
    }

    /// The window appeared. Returns true the first time only.
    pub fn window_opened(&mut self) -> bool {
        if self.window_open || self.phase == Phase::Ended {
            return false;
        }
        self.window_open = true;
        if self.phase == Phase::Starting {
            self.phase = Phase::Running;
        }
        true
    }

    /// Record an issue from the log. Returns false if the same message was already recorded.
    pub fn add_issue(&mut self, issue: ScrcpyIssue) -> bool {
        if self.issues.iter().any(|i| i.message == issue.message) {
            return false;
        }
        self.issues.push(issue);
        true
    }

    /// The caller asked to stop. Returns true if scrcpy should now be told to close.
    pub fn request_stop(&mut self) -> bool {
        if matches!(self.phase, Phase::Stopping | Phase::Ended) {
            return false;
        }
        self.stop_requested = true;
        self.phase = Phase::Stopping;
        true
    }

    pub fn begin_switch(&mut self, to: InputMode) -> std::result::Result<(), SwitchRefusal> {
        if self.phase == Phase::Running && self.mode == to {
            return Err(SwitchRefusal::AlreadyInMode);
        }
        self.begin_restart()
    }

    /// A restart with changed options, in whatever input mode: allowed whenever the session
    /// is running (window up) and not already switching.
    pub fn begin_restart(&mut self) -> std::result::Result<(), SwitchRefusal> {
        match self.phase {
            Phase::Switching => Err(SwitchRefusal::InProgress),
            Phase::Starting | Phase::Stopping | Phase::Ended => Err(SwitchRefusal::NotRunning),
            Phase::Running => {
                self.phase = Phase::Switching;
                Ok(())
            }
        }
    }

    /// The new process is up in `to`; the machine is Running again in that mode.
    pub fn switch_succeeded(&mut self, to: InputMode) {
        if self.phase == Phase::Switching {
            self.mode = to;
            self.phase = Phase::Running;
            self.window_open = true;
        }
    }

    /// The switch did not happen and the old session carries on.
    pub fn switch_failed(&mut self) {
        if self.phase == Phase::Switching {
            self.phase = Phase::Running;
        }
    }

    /// A switch closed the old process and the new one could not be started: the session is
    /// over. `what` names the operation ("Switching input mode", "Restarting the session").
    pub fn switch_failed_fatally(&mut self, what: &str, message: &str) -> SessionEnd {
        self.phase = Phase::Ended;
        SessionEnd {
            reason: EndReason::SwitchFailed,
            exit_code: None,
            message: format!("{what} failed and the session is closed: {message}."),
            issues: self.issues.clone(),
        }
    }

    /// The scrcpy process the session is attached to exited. Decides why the session ended.
    pub fn process_exited(&mut self, code: Option<i32>) -> SessionEnd {
        let was_open = self.window_open;
        let stop = self.stop_requested;
        self.phase = Phase::Ended;
        let last_error = self
            .issues
            .iter()
            .rev()
            .find(|i| i.severity == IssueSeverity::Error)
            .map(|i| match &i.hint {
                Some(h) => format!("{} {}", i.message, h),
                None => i.message.clone(),
            });
        let (reason, message) = if stop {
            (EndReason::StoppedByCaller, "The session was stopped.".to_string())
        } else {
            match code {
                Some(0) if was_open => (EndReason::WindowClosed, "The mirror window was closed.".to_string()),
                Some(0) => (
                    EndReason::StartFailed,
                    last_error.unwrap_or_else(|| "scrcpy exited before showing a window.".to_string()),
                ),
                Some(2) => (
                    EndReason::DeviceDisconnected,
                    "The device was disconnected (cable unplugged, wireless debugging switched off, or Wi-Fi dropped)."
                        .to_string(),
                ),
                Some(_) if !was_open => (
                    EndReason::StartFailed,
                    last_error.unwrap_or_else(|| "scrcpy could not start the mirror.".to_string()),
                ),
                Some(_) => (
                    EndReason::Crashed,
                    last_error.unwrap_or_else(|| "scrcpy stopped with an error.".to_string()),
                ),
                None => (EndReason::Killed, "scrcpy was terminated from outside.".to_string()),
            }
        };
        SessionEnd { reason, exit_code: code, message, issues: self.issues.clone() }
    }
}

/// True for the scrcpy log lines that show the window and decoder are up.
pub fn is_window_ready_line(line: &str) -> bool {
    let l = line.trim_start();
    l.starts_with("INFO: Renderer:") || l.starts_with("INFO: Texture:")
}

/// Turn a scrcpy log line into an issue if it is one. Info lines and stack frames give `None`.
pub fn classify_log_line(line: &str) -> Option<ScrcpyIssue> {
    let raw = line.trim();
    let body = raw.strip_prefix("[server] ").unwrap_or(raw);
    let (severity, text) = if let Some(t) = body.strip_prefix("ERROR:") {
        (IssueSeverity::Error, t.trim())
    } else if let Some(t) = body.strip_prefix("WARN:") {
        (IssueSeverity::Warning, t.trim())
    } else if body.starts_with("adb: error:") || body.starts_with("adb.exe: error:") {
        (IssueSeverity::Error, body)
    } else {
        return None;
    };
    // Stack frames of a Java exception arrive as separate ERROR lines.
    if text.is_empty() || text.starts_with("at ") || text.starts_with("Caused by:") || text.starts_with("...") {
        return None;
    }
    let low = text.to_lowercase();
    let mk = |sev: IssueSeverity, message: &str, hint: Option<&str>| ScrcpyIssue {
        severity: sev,
        message: message.to_string(),
        hint: hint.map(|h| h.to_string()),
        raw: raw.to_string(),
    };

    let issue = if low.contains("could not find any adb device") {
        mk(
            IssueSeverity::Error,
            "No Android device is connected.",
            Some("Plug the device in with USB debugging on, or turn on wireless debugging, then try again."),
        )
    } else if low.contains("could not find adb device") || low.contains("device") && low.contains("not found") {
        mk(
            IssueSeverity::Error,
            "That device is no longer connected.",
            Some("Reconnect it, then start the mirror again."),
        )
    } else if low.contains("unauthorized") {
        mk(
            IssueSeverity::Error,
            "The device has not authorised this computer.",
            Some("Unlock the device and accept the debugging prompt, or pair it again for wireless debugging."),
        )
    } else if low.contains("inject_events") || low.contains("injecting input events") || low.contains("security settings") {
        mk(
            IssueSeverity::Error,
            "The device refused input from the computer.",
            Some("In Developer options turn on 'USB debugging (Security settings)'. On ColorOS/OnePlus turn on 'Disable permission monitoring', then reconnect."),
        )
    } else if low.contains("capture/encoding error") {
        mk(
            IssueSeverity::Warning,
            "The device reported a screen-capture error while starting; scrcpy retries by itself (seen on the HarmonyOS tablet).",
            None,
        )
    } else if low.contains("server connection failed") || low.contains("could not connect to the server") {
        mk(
            IssueSeverity::Error,
            "scrcpy could not reach its helper program on the device.",
            Some("Unlock the device and check the connection is stable; if it repeats, switch USB debugging or wireless debugging off and on."),
        )
    } else if low.contains("device disconnected") || low.contains("connection lost") {
        mk(IssueSeverity::Error, "The device was disconnected.", None)
    } else if low.contains("adb server version") && low.contains("doesn't match") {
        mk(
            IssueSeverity::Error,
            "A different adb server is running and scrcpy's adb tried to replace it.",
            Some("Close the other adb (Android Studio, another adb.exe) or give AxiHub its own adb port."),
        )
    } else if low.contains("address already in use") || low.contains("could not listen on port") {
        mk(IssueSeverity::Error, "scrcpy's local port is already in use.", Some("Close other scrcpy windows and try again."))
    } else if low.contains("audio") && (low.contains("not supported") || low.contains("failed") || low.contains("disabled")) {
        mk(
            IssueSeverity::Warning,
            "Audio could not be captured; the mirror continues without sound.",
            Some("Audio forwarding needs Android 11 or newer, and only one scrcpy can capture a device's audio at a time."),
        )
    } else if low.contains("new-display") || low.contains("virtual display") {
        mk(
            IssueSeverity::Error,
            "The device could not create a virtual display.",
            Some("Virtual displays need Android 10 or newer; some manufacturers' versions do not support them."),
        )
    } else {
        ScrcpyIssue { severity, message: text.to_string(), hint: None, raw: raw.to_string() }
    };
    Some(issue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_lifecycle() {
        let mut m = Machine::new(InputMode::Touch);
        assert_eq!(m.phase(), Phase::Starting);
        assert!(m.window_opened());
        assert!(!m.window_opened(), "only the first window counts");
        assert_eq!(m.phase(), Phase::Running);
        let end = m.process_exited(Some(0));
        assert_eq!(end.reason, EndReason::WindowClosed);
        assert_eq!(m.phase(), Phase::Ended);
    }

    #[test]
    fn exit_classification() {
        let run = |open: bool, stop: bool, code: Option<i32>| {
            let mut m = Machine::new(InputMode::Touch);
            if open {
                m.window_opened();
            }
            if stop {
                m.request_stop();
            }
            m.process_exited(code).reason
        };
        assert_eq!(run(true, true, Some(1)), EndReason::StoppedByCaller);
        assert_eq!(run(true, true, None), EndReason::StoppedByCaller);
        assert_eq!(run(true, false, Some(0)), EndReason::WindowClosed);
        assert_eq!(run(false, false, Some(0)), EndReason::StartFailed);
        assert_eq!(run(true, false, Some(2)), EndReason::DeviceDisconnected);
        assert_eq!(run(false, false, Some(2)), EndReason::DeviceDisconnected);
        assert_eq!(run(false, false, Some(1)), EndReason::StartFailed);
        assert_eq!(run(true, false, Some(1)), EndReason::Crashed);
        assert_eq!(run(true, false, None), EndReason::Killed);
    }

    #[test]
    fn end_message_uses_last_error_issue() {
        let mut m = Machine::new(InputMode::Touch);
        m.add_issue(classify_log_line("ERROR: Could not find any ADB device").unwrap());
        let end = m.process_exited(Some(1));
        assert_eq!(end.reason, EndReason::StartFailed);
        assert!(end.message.contains("No Android device is connected"), "{}", end.message);
        assert!(end.message.contains("Plug the device in"));
        assert_eq!(end.issues.len(), 1);
    }

    #[test]
    fn warnings_do_not_become_the_end_message() {
        let mut m = Machine::new(InputMode::Touch);
        m.add_issue(classify_log_line("[server] ERROR: Capture/encoding error: java.lang.IllegalArgumentException").unwrap());
        m.window_opened();
        let end = m.process_exited(Some(1));
        assert_eq!(end.reason, EndReason::Crashed);
        assert_eq!(end.message, "scrcpy stopped with an error.");
    }

    #[test]
    fn stop_is_idempotent_and_blocks_switch() {
        let mut m = Machine::new(InputMode::Touch);
        m.window_opened();
        assert!(m.request_stop());
        assert!(!m.request_stop());
        assert_eq!(m.begin_switch(InputMode::Mouse), Err(SwitchRefusal::NotRunning));
    }

    #[test]
    fn switch_transitions() {
        let mut m = Machine::new(InputMode::Touch);
        assert_eq!(m.begin_switch(InputMode::Mouse), Err(SwitchRefusal::NotRunning), "not before the window is up");
        m.window_opened();
        assert_eq!(m.begin_switch(InputMode::Touch), Err(SwitchRefusal::AlreadyInMode));
        assert_eq!(m.begin_switch(InputMode::Mouse), Ok(()));
        assert_eq!(m.phase(), Phase::Switching);
        assert_eq!(m.begin_switch(InputMode::Touch), Err(SwitchRefusal::InProgress));
        m.switch_failed();
        assert_eq!((m.phase(), m.mode()), (Phase::Running, InputMode::Touch));
        m.begin_switch(InputMode::Mouse).unwrap();
        m.switch_succeeded(InputMode::Mouse);
        assert_eq!((m.phase(), m.mode()), (Phase::Running, InputMode::Mouse));
        assert!(m.window_open());
    }

    #[test]
    fn nothing_changes_after_end() {
        let mut m = Machine::new(InputMode::Touch);
        m.process_exited(Some(1));
        assert!(!m.window_opened());
        assert!(!m.request_stop());
        assert_eq!(m.phase(), Phase::Ended);
    }

    #[test]
    fn issue_classification() {
        assert!(classify_log_line("INFO: Renderer: direct3d11").is_none());
        assert!(classify_log_line("[server] INFO: Device: [OnePlus] OnePlus PJE110 (Android 16)").is_none());
        assert!(classify_log_line("[server] ERROR:     at com.genymobile.scrcpy.video.X.run(X.java:1)").is_none());
        let cap = classify_log_line("[server] ERROR: Capture/encoding error: java.lang.IllegalArgumentException").unwrap();
        assert_eq!(cap.severity, IssueSeverity::Warning);
        let inj = classify_log_line("WARN: Could not inject: INJECT_EVENTS permission denied").unwrap();
        assert!(inj.hint.unwrap().contains("Disable permission monitoring"));
        let any = classify_log_line("ERROR: Something new and strange").unwrap();
        assert_eq!(any.severity, IssueSeverity::Error);
        assert_eq!(any.message, "Something new and strange");
        assert!(classify_log_line("adb: error: device unauthorized.").unwrap().message.contains("authorised"));
        assert!(is_window_ready_line("INFO: Renderer: direct3d11"));
        assert!(!is_window_ready_line("INFO: Video decoding: d3d11va"));
    }
}
