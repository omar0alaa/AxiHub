mod common;

use axihub_devicetools::session::{
    EndReason, GeometrySource, InputMode, Mirror, MirrorOptions, SessionConfig, SessionEvent, SwitchStrategy,
    WindowGeometry,
};
use axihub_devicetools::{Error, Phase};
use common::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::broadcast::Receiver;

fn scenario(scrcpy: Value) -> Value {
    json!({ "devices": [tablet("TAB1"), { "serial": "UNAUTH", "state": "unauthorized" }, { "serial": "OFF", "state": "offline" }], "scrcpy": scrcpy })
}

fn mirror(fake: &Fake, strategy: SwitchStrategy) -> Mirror {
    Mirror::new(
        fake.adb(),
        SessionConfig {
            stop_grace: Duration::from_millis(400),
            window_timeout: Duration::from_secs(5),
            switch_strategy: strategy,
            window_probe: fake.probe(),
        },
    )
}

async fn next_matching(rx: &mut Receiver<SessionEvent>, what: &str, mut f: impl FnMut(&SessionEvent) -> bool) -> SessionEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let e = rx.recv().await.expect("event channel closed");
            if f(&e) {
                return e;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

#[tokio::test]
async fn start_reports_window_and_passes_every_option() {
    let fake = Fake::new(scenario(json!({})));
    let mut o = MirrorOptions::new("TAB1");
    o.audio = false;
    o.turn_screen_off = true;
    o.stay_awake = true;
    o.window_title = Some("AxiHub - Tablet".into());
    o.window = Some(WindowGeometry { x: 10, y: 20, width: 400, height: 800 });
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Auto).start(o).await.unwrap();

    let started = next_matching(&mut rx, "started", |e| matches!(e, SessionEvent::Started { .. })).await;
    let SessionEvent::Started { pid, .. } = started else { unreachable!() };
    let opened = next_matching(&mut rx, "window", |e| matches!(e, SessionEvent::WindowOpened { .. })).await;
    match opened {
        SessionEvent::WindowOpened { geometry, millis_since_start } => {
            assert_eq!(geometry, Some(WindowGeometry { x: 10, y: 20, width: 400, height: 800 }));
            assert!(millis_since_start < 5000);
        }
        _ => unreachable!(),
    }
    let st = h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    assert_eq!((st.phase, st.window_open, st.input_mode), (Phase::Running, true, InputMode::Touch));
    assert_eq!(h.window_geometry(), Some(WindowGeometry { x: 10, y: 20, width: 400, height: 800 }));

    let args = fake.scrcpy_args(pid);
    for want in ["--serial=TAB1", "--window-title=AxiHub - Tablet", "--keyboard=sdk", "--mouse=sdk", "--no-audio", "--turn-screen-off", "--stay-awake", "--window-x=10", "--window-y=20", "--window-width=400", "--window-height=800"] {
        assert!(args.contains(&want.to_string()), "missing {want}: {args:?}");
    }
    h.stop().await;
}

#[tokio::test]
async fn the_icon_folder_reaches_scrcpy_as_an_environment_variable() {
    let fake = Fake::new(scenario(json!({})));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let plain = h.status().pid.unwrap();
    assert_eq!(fake.scrcpy_icon_dir(plain), None, "without the option scrcpy keeps its own icon");
    h.stop().await;

    let icons = fake.path().join("icons");
    let mut o = MirrorOptions::new("TAB1");
    o.icon_dir = Some(icons.clone());
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(o).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let pid = h.status().pid.unwrap();
    assert_eq!(fake.scrcpy_icon_dir(pid), Some(icons.display().to_string()));

    // A restart with new options carries the folder along.
    let mut again = MirrorOptions::new("TAB1");
    again.icon_dir = Some(icons.clone());
    again.audio = false;
    h.restart_with(again).await.unwrap();
    let after = h.status().pid.unwrap();
    assert_ne!(after, pid);
    assert_eq!(fake.scrcpy_icon_dir(after), Some(icons.display().to_string()));
    h.stop().await;
}

#[tokio::test]
async fn stop_closes_politely_when_it_can() {
    let fake = Fake::new(scenario(json!({})));
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let pid = h.status().pid.unwrap();
    let t = Instant::now();
    let end = h.stop().await;
    assert_eq!(end.reason, EndReason::StoppedByCaller);
    assert!(t.elapsed() < Duration::from_millis(350), "a polite close should not need the 400 ms grace: {:?}", t.elapsed());
    assert!(!pid_alive(pid));
    assert!(matches!(next_matching(&mut rx, "ended", |e| matches!(e, SessionEvent::Ended(_))).await, SessionEvent::Ended(_)));
    // Stopping again, and waiting, are harmless.
    assert_eq!(h.stop().await.reason, EndReason::StoppedByCaller);
    assert_eq!(h.status().phase, Phase::Ended);
}

#[tokio::test]
async fn stop_kills_a_scrcpy_that_ignores_the_close_request() {
    let fake = Fake::new(scenario(json!({ "ignore_close": true })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let pid = h.status().pid.unwrap();
    let t = Instant::now();
    let end = h.stop().await;
    assert_eq!(end.reason, EndReason::StoppedByCaller);
    assert!(t.elapsed() >= Duration::from_millis(350), "should have waited out the grace period first");
    assert!(wait_until(Duration::from_secs(2), || !pid_alive(pid)).await, "scrcpy is still running");
}

#[tokio::test]
async fn dropping_the_last_handle_stops_the_session() {
    let fake = Fake::new(scenario(json!({})));
    let (h, rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let pid = h.status().pid.unwrap();
    let h2 = h.clone();
    drop(h);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(pid_alive(pid), "a clone is still alive");
    drop(h2);
    drop(rx);
    assert!(wait_until(Duration::from_secs(4), || !pid_alive(pid)).await, "scrcpy outlived its handles");
}

#[tokio::test]
async fn the_reason_a_session_ended_is_reported() {
    // The user closes the window.
    let fake = Fake::new(scenario(json!({ "exit_after_ms": 600, "exit_code": 0 })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), h.wait()).await.unwrap();
    assert_eq!(end.reason, EndReason::WindowClosed);

    // The device is unplugged.
    let fake = Fake::new(scenario(json!({ "exit_after_ms": 600, "exit_code": 2 })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), h.wait()).await.unwrap();
    assert_eq!(end.reason, EndReason::DeviceDisconnected);
    assert!(end.message.contains("disconnected"));

    // scrcpy fails to start.
    let fake = Fake::new(scenario(json!({ "fail_no_device": true })));
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), h.wait()).await.unwrap();
    assert_eq!(end.reason, EndReason::StartFailed);
    assert!(end.message.contains("No Android device is connected") && end.message.contains("Plug the device in"), "{}", end.message);
    assert_eq!(end.exit_code, Some(1));
    let issue = next_matching(&mut rx, "issue", |e| matches!(e, SessionEvent::Issue(_))).await;
    assert!(matches!(issue, SessionEvent::Issue(i) if i.raw.contains("Could not find any ADB device")));
    assert!(h.wait_for_window(Duration::from_secs(1)).await.is_err());
}

#[tokio::test]
async fn the_capture_error_the_tablet_logs_is_a_warning_not_the_end() {
    let fake = Fake::new(scenario(json!({ "capture_error": true })));
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let e = next_matching(&mut rx, "warning", |e| matches!(e, SessionEvent::Issue(_))).await;
    match e {
        SessionEvent::Issue(i) => {
            assert_eq!(i.severity, axihub_devicetools::session::IssueSeverity::Warning);
            assert!(i.message.contains("HarmonyOS"), "{}", i.message);
        }
        _ => unreachable!(),
    }
    assert_eq!(h.status().phase, Phase::Running);
    h.stop().await;
}

#[tokio::test]
async fn a_device_that_is_not_ready_is_refused_with_what_to_do() {
    let fake = Fake::new(scenario(json!({})));
    let m = mirror(&fake, SwitchStrategy::Auto);
    match m.start(MirrorOptions::new("UNAUTH")).await.err().unwrap() {
        Error::DeviceNotReady { action, .. } => assert!(action.contains("Allow USB debugging"), "{action}"),
        other => panic!("{other}"),
    }
    assert!(matches!(m.start(MirrorOptions::new("OFF")).await.err().unwrap(), Error::DeviceNotReady { .. }));
    assert!(matches!(m.start(MirrorOptions::new("GONE")).await.err().unwrap(), Error::DeviceNotFound(_)));
    assert!(matches!(m.start(MirrorOptions::new("")).await.err().unwrap(), Error::InvalidArgument(_)));
    // scrcpy was never started for any of them.
    assert!(!fake.path().join("scrcpy.pid").exists());
}

#[tokio::test]
async fn no_window_means_wait_for_window_times_out() {
    let fake = Fake::new(scenario(json!({ "no_window": true })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    assert!(matches!(h.wait_for_window(Duration::from_millis(700)).await, Err(Error::Session(_))));
    assert_eq!(h.status().phase, Phase::Starting);
    h.stop().await;
}

#[tokio::test]
async fn switching_input_mode_overlaps_and_keeps_the_window() {
    let fake = Fake::new(scenario(json!({ "window_delay_ms": 200 })));
    let mut o = MirrorOptions::new("TAB1");
    o.window = Some(WindowGeometry { x: 55, y: 66, width: 321, height: 654 });
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Auto).start(o).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let old_pid = h.status().pid.unwrap();

    let report = h.switch_input_mode(InputMode::Mouse).await.unwrap();
    assert_eq!((report.from, report.to, report.strategy), (InputMode::Touch, InputMode::Mouse, SwitchStrategy::Overlap));
    assert_eq!(report.geometry_source, GeometrySource::Probed);
    let g = WindowGeometry { x: 55, y: 66, width: 321, height: 654 };
    assert_eq!(report.geometry_requested, Some(g));
    assert_eq!(report.geometry_after, Some(g));
    assert!(report.window_ready_ms >= 150, "the new fake window takes 200 ms: {report:?}");
    assert!(report.total_ms >= report.window_ready_ms && report.total_ms >= report.old_closed_ms);

    let st = h.status();
    assert_eq!((st.phase, st.input_mode, st.window_open), (Phase::Running, InputMode::Mouse, true));
    let new_pid = st.pid.unwrap();
    assert_ne!(new_pid, old_pid);
    assert!(wait_until(Duration::from_secs(2), || !pid_alive(old_pid)).await, "old scrcpy still running");

    let args = fake.scrcpy_args(new_pid);
    for want in ["--keyboard=uhid", "--mouse=uhid", "--window-x=55", "--window-y=66", "--window-width=321", "--window-height=654"] {
        assert!(args.contains(&want.to_string()), "missing {want}: {args:?}");
    }
    next_matching(&mut rx, "switch finished", |e| matches!(e, SessionEvent::SwitchFinished(_))).await;

    // And back again.
    let back = h.switch_input_mode(InputMode::Touch).await.unwrap();
    assert_eq!(back.to, InputMode::Touch);
    assert!(fake.scrcpy_args(h.status().pid.unwrap()).contains(&"--mouse=sdk".to_string()));
    let end = h.stop().await;
    assert_eq!(end.reason, EndReason::StoppedByCaller);
}

#[tokio::test]
async fn a_session_that_changes_the_device_is_switched_one_at_a_time() {
    // Overlapping would let the old process's clean-up undo the new one's screen-off and
    // stay-awake settings, so Auto must pick Sequential.
    let fake = Fake::new(scenario(json!({})));
    let mut o = MirrorOptions::new("TAB1");
    o.turn_screen_off = true;
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(o).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let old_pid = h.status().pid.unwrap();
    let report = h.switch_input_mode(InputMode::Mouse).await.unwrap();
    assert_eq!(report.strategy, SwitchStrategy::Sequential);
    assert!(!pid_alive(old_pid), "sequential: the old one is gone before the new window");
    assert!(fake.scrcpy_args(h.status().pid.unwrap()).contains(&"--turn-screen-off".to_string()));
    h.stop().await;
}

#[tokio::test]
async fn a_failed_overlapped_switch_leaves_the_old_session_running() {
    let fake = Fake::new(scenario(json!({ "fail_in_mouse_mode": true })));
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Overlap).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let pid = h.status().pid.unwrap();
    let err = h.switch_input_mode(InputMode::Mouse).await.unwrap_err();
    assert!(err.to_string().contains("did not start"), "{err}");
    next_matching(&mut rx, "switch failed", |e| matches!(e, SessionEvent::SwitchFailed { .. })).await;
    let st = h.status();
    assert_eq!((st.phase, st.input_mode, st.pid), (Phase::Running, InputMode::Touch, Some(pid)));
    assert!(pid_alive(pid));
    h.stop().await;
}

#[tokio::test]
async fn a_failed_sequential_switch_ends_the_session_and_says_so() {
    let fake = Fake::new(scenario(json!({ "fail_in_mouse_mode": true })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Sequential).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    assert!(h.switch_input_mode(InputMode::Mouse).await.is_err());
    let end = h.wait().await;
    assert_eq!(end.reason, EndReason::SwitchFailed);
    assert!(end.message.contains("Switching input mode failed"), "{}", end.message);
}

#[tokio::test]
async fn switch_requests_are_validated() {
    let fake = Fake::new(scenario(json!({ "window_delay_ms": 400 })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    // Before the window is up.
    assert!(h.switch_input_mode(InputMode::Mouse).await.is_err());
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    // Same mode.
    assert!(h.switch_input_mode(InputMode::Touch).await.is_err());
    h.stop().await;
    // After the end.
    assert!(h.switch_input_mode(InputMode::Mouse).await.is_err());
}

#[tokio::test]
async fn stopping_during_a_switch_stops_everything() {
    let fake = Fake::new(scenario(json!({ "window_delay_ms": 1200 })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Overlap).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let old = h.status().pid.unwrap();
    let h2 = h.clone();
    let sw = tokio::spawn(async move { h2.switch_input_mode(InputMode::Mouse).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let end = h.stop().await;
    assert_eq!(end.reason, EndReason::StoppedByCaller);
    assert!(sw.await.unwrap().is_err());
    assert!(wait_until(Duration::from_secs(2), || !pid_alive(old)).await);
    // Both scrcpy processes this test started are gone.
    let log = std::fs::read_to_string(fake.path().join("scrcpy.log")).unwrap();
    for line in log.lines() {
        let pid: u32 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
        assert!(wait_until(Duration::from_secs(2), || !pid_alive(pid)).await, "pid {pid} survived");
    }
}

#[tokio::test]
async fn restarting_with_changed_options_keeps_the_window_and_overlaps() {
    let fake = Fake::new(scenario(json!({ "window_delay_ms": 200 })));
    let mut o = MirrorOptions::new("TAB1");
    o.window = Some(WindowGeometry { x: 55, y: 66, width: 321, height: 654 });
    o.window_title = Some("AxiHub - Tablet".into());
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Auto).start(o.clone()).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let old_pid = h.status().pid.unwrap();

    // Same input mode, other options: allowed (switch_input_mode refuses a same-mode request).
    assert!(h.switch_input_mode(InputMode::Touch).await.is_err());
    let mut changed = o.clone();
    changed.audio = false;
    changed.window_title = Some("AxiHub - Tablet (no sound)".into());
    changed.extra_args = vec!["--max-fps=30".into()];
    let report = h.restart_with(changed.clone()).await.unwrap();
    assert_eq!((report.from, report.to, report.strategy), (InputMode::Touch, InputMode::Touch, SwitchStrategy::Overlap));
    let g = WindowGeometry { x: 55, y: 66, width: 321, height: 654 };
    assert_eq!((report.geometry_source, report.geometry_requested, report.geometry_after), (GeometrySource::Probed, Some(g), Some(g)));
    let st = h.status();
    let new_pid = st.pid.unwrap();
    assert_ne!(new_pid, old_pid);
    assert_eq!((st.phase, st.window_open), (Phase::Running, true));
    assert!(wait_until(Duration::from_secs(2), || !pid_alive(old_pid)).await, "the old scrcpy is closed once the new window is up");
    let args = fake.scrcpy_args(new_pid);
    for want in ["--no-audio", "--window-title=AxiHub - Tablet (no sound)", "--max-fps=30", "--window-x=55", "--window-width=321"] {
        assert!(args.contains(&want.to_string()), "missing {want}: {args:?}");
    }
    next_matching(&mut rx, "switch finished", |e| matches!(e, SessionEvent::SwitchFinished(_))).await;

    // The new options are the session's now: a later mode switch keeps them.
    h.switch_input_mode(InputMode::Mouse).await.unwrap();
    let args = fake.scrcpy_args(h.status().pid.unwrap());
    assert!(args.contains(&"--no-audio".to_string()) && args.contains(&"--keyboard=uhid".to_string()), "{args:?}");

    // The mode can change in a restart too.
    let mut mouse = changed.clone();
    mouse.input_mode = InputMode::Touch;
    let r = h.restart_with(mouse).await.unwrap();
    assert_eq!((r.from, r.to), (InputMode::Mouse, InputMode::Touch));
    assert_eq!(h.status().input_mode, InputMode::Touch);
    assert_eq!(h.stop().await.reason, EndReason::StoppedByCaller);
}

#[tokio::test]
async fn a_restart_that_touches_the_device_closes_the_old_session_first() {
    // The new options keep the device awake: overlapping would let the old process's clean-up undo it.
    let fake = Fake::new(scenario(json!({})));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let old_pid = h.status().pid.unwrap();
    let mut o = MirrorOptions::new("TAB1");
    o.stay_awake = true;
    let report = h.restart_with(o).await.unwrap();
    assert_eq!(report.strategy, SwitchStrategy::Sequential);
    assert!(!pid_alive(old_pid));
    assert!(fake.scrcpy_args(h.status().pid.unwrap()).contains(&"--stay-awake".to_string()));
    // And back to plain options: the old ones had stay-awake, so this is sequential too.
    assert_eq!(h.restart_with(MirrorOptions::new("TAB1")).await.unwrap().strategy, SwitchStrategy::Sequential);
    // Plain to plain overlaps.
    assert_eq!(h.restart_with(MirrorOptions::new("TAB1")).await.unwrap().strategy, SwitchStrategy::Overlap);
    h.stop().await;
}

#[tokio::test]
async fn restart_requests_are_validated_and_failures_are_handled_as_for_a_switch() {
    let fake = Fake::new(scenario(json!({ "fail_in_mouse_mode": true, "window_delay_ms": 300 })));
    let (h, mut rx) = mirror(&fake, SwitchStrategy::Overlap).start(MirrorOptions::new("TAB1")).await.unwrap();
    // Before the window is up.
    assert!(h.restart_with(MirrorOptions::new("TAB1")).await.is_err());
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    // Another device is a new session, not a restart.
    let e = h.restart_with(MirrorOptions::new("OTHER")).await.unwrap_err();
    assert!(matches!(e, Error::InvalidArgument(_)), "{e}");
    // An overlapped restart that cannot start leaves the old session running.
    let pid = h.status().pid.unwrap();
    let mut mouse = MirrorOptions::new("TAB1");
    mouse.input_mode = InputMode::Mouse;
    let err = h.restart_with(mouse.clone()).await.unwrap_err();
    assert!(err.to_string().contains("did not start"), "{err}");
    next_matching(&mut rx, "restart failed", |e| matches!(e, SessionEvent::SwitchFailed { .. })).await;
    assert_eq!((h.status().phase, h.status().pid), (Phase::Running, Some(pid)));
    h.stop().await;
    assert!(h.restart_with(MirrorOptions::new("TAB1")).await.is_err(), "after the end");

    // A sequential one ends the session and says it was a restart.
    let fake = Fake::new(scenario(json!({ "fail_in_mouse_mode": true })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Sequential).start(MirrorOptions::new("TAB1")).await.unwrap();
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    assert!(h.restart_with(mouse).await.is_err());
    let end = h.wait().await;
    assert_eq!(end.reason, EndReason::SwitchFailed);
    assert!(end.message.contains("Restarting the session failed"), "{}", end.message);
}

#[tokio::test]
async fn the_window_is_brought_to_the_front() {
    let fake = Fake::new(scenario(json!({ "window_delay_ms": 400 })));
    let (h, _rx) = mirror(&fake, SwitchStrategy::Auto).start(MirrorOptions::new("TAB1")).await.unwrap();
    // No window yet: nothing to raise.
    assert!(!h.bring_to_front());
    h.wait_for_window(Duration::from_secs(5)).await.unwrap();
    let pid = h.status().pid.unwrap();
    assert!(h.bring_to_front());
    assert!(fake.path().join(format!("scrcpy-{pid}.front")).exists(), "the probe was asked to raise that process's window");
    // After a restart the new process's window is the one raised.
    h.restart_with(MirrorOptions::new("TAB1")).await.unwrap();
    let new_pid = h.status().pid.unwrap();
    assert_ne!(new_pid, pid);
    assert!(h.bring_to_front());
    assert!(fake.path().join(format!("scrcpy-{new_pid}.front")).exists());
    h.stop().await;
    assert!(!h.bring_to_front(), "a session that ended has no window");
}
