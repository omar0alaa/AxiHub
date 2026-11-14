mod common;

use axihub_devicetools::adb::{AdbOptions, MismatchPolicy};
use axihub_devicetools::Error;
use common::*;
use serde_json::json;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Defect 1 from the device session: the launcher hung whenever it had to start the adb server
/// itself, because the server inherited the launcher's output pipes. The fake adb starts its
/// server exactly like that (inherited stdio), so this test fails with the spike's approach.
#[tokio::test]
async fn starting_the_server_does_not_hang_when_the_daemon_inherits_stdio() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let adb = fake.adb();
    assert_eq!(fake.server_version(), None, "no server yet");

    let t = Instant::now();
    let status = tokio::time::timeout(Duration::from_secs(8), adb.ensure_server())
        .await
        .expect("ensure_server hung")
        .unwrap();
    assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
    assert!(status.running);
    assert_eq!(fake.server_version(), Some(41), "the server really is up and stays up");

    // And ordinary commands work straight after.
    let devs = tokio::time::timeout(Duration::from_secs(8), adb.list_devices_basic()).await.expect("hung").unwrap();
    assert_eq!(devs.len(), 1);
}

/// The same hang through the other door: a command that is run while no server exists makes
/// adb start one inline, with our pipes. The library checks the server first, so this never
/// happens through the public API; here the unchecked path is used on purpose to prove that
/// even then the call returns (output is read with a grace period, not until EOF).
#[tokio::test]
async fn a_command_that_starts_the_server_itself_still_returns() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let adb = fake.adb();
    assert_eq!(fake.server_version(), None);
    let t = Instant::now();
    let out = tokio::time::timeout(Duration::from_secs(8), adb.run_without_server_check(&["devices", "-l"], Duration::from_secs(6)))
        .await
        .expect("hung")
        .unwrap();
    assert!(out.success);
    assert!(out.stdout.contains("TAB1"), "{}", out.stdout);
    assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
}

/// Proof that the two tests above can fail: the spike's approach (pipes, read to EOF) blocks
/// on the very same fake. If this test ever stops passing the fake no longer reproduces the
/// defect and the tests above prove nothing.
#[test]
fn the_spikes_approach_does_hang_on_the_fake() {
    let fake = Fake::new(json!({}));
    let mut child = Command::new(fake.path().join(exe_name("adb")))
        .arg("start-server")
        .env("ANDROID_ADB_SERVER_PORT", fake.port.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut s);
        let _ = tx.send(());
    });
    let _ = child.wait();
    // The launcher has exited, yet the pipe is still held by the daemon.
    assert!(rx.recv_timeout(Duration::from_millis(2500)).is_err(), "the pipe closed; the fake no longer reproduces the defect");
    kill_server(fake.port); // releases the pipe so the reader thread can finish
    assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
}

#[tokio::test]
async fn a_server_with_a_different_protocol_is_left_alone() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    // Somebody else's adb server, protocol 40, already running.
    let mut theirs = Command::new(fake.path().join(exe_name("adb")))
        .args(["fork-server", "40"])
        .env("ANDROID_ADB_SERVER_PORT", fake.port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_until(Duration::from_secs(5), || fake.server_version() == Some(40)).await);

    let adb = fake.adb();
    let err = adb.ensure_server().await.unwrap_err();
    match err {
        Error::ServerVersionMismatch { running, bundled, .. } => {
            assert_eq!((running, bundled), (40, 41));
        }
        other => panic!("{other}"),
    }
    // Every public call fails the same way and none of them touched their server.
    assert!(adb.list_devices().await.is_err());
    assert!(adb.pair("1.2.3.4:5555", "123456").await.is_err());
    assert!(adb.mirror().start(axihub_devicetools::MirrorOptions::new("TAB1")).await.is_err());
    assert_eq!(fake.server_version(), Some(40), "their server was not killed");
    // (The first log line is the test starting "their" server.)
    let log: Vec<_> = fake.adb_log().into_iter().filter(|l| !l.starts_with("fork-server")).collect();
    assert!(log.iter().all(|l| l == "version"), "adb was invoked beyond `version`: {log:?}");

    // The status call reports it without touching it, too.
    let st = adb.server_status().await;
    assert_eq!((st.running, st.compatible, st.server_protocol), (true, Some(false), Some(40)));
    kill_server(fake.port);
    let _ = theirs.wait();
}

#[tokio::test]
async fn a_mismatched_server_is_replaced_only_when_asked() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let mut theirs = Command::new(fake.path().join(exe_name("adb")))
        .args(["fork-server", "40"])
        .env("ANDROID_ADB_SERVER_PORT", fake.port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_until(Duration::from_secs(5), || fake.server_version() == Some(40)).await);

    let adb = fake.adb_with(AdbOptions { on_version_mismatch: MismatchPolicy::Replace, ..AdbOptions::default() });
    let st = adb.ensure_server().await.unwrap();
    assert_eq!(st.server_protocol, Some(41));
    assert_eq!(fake.server_version(), Some(41));
    let _ = theirs.wait();
    assert_eq!(adb.list_devices_basic().await.unwrap().len(), 1);
}

#[tokio::test]
async fn kill_server_is_explicit_and_works() {
    let fake = Fake::new(json!({}));
    let adb = fake.adb();
    adb.ensure_server().await.unwrap();
    assert!(adb.server_status().await.running);
    adb.kill_server().await.unwrap();
    assert_eq!(fake.server_version(), None);
    // And it comes back on demand.
    adb.ensure_server().await.unwrap();
    assert_eq!(fake.server_version(), Some(41));
}

#[tokio::test]
async fn something_that_is_not_adb_on_the_port_is_reported_not_trampled() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    // Accept and say nothing useful.
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let _ = std::io::Write::write_all(&mut s, b"HELLO NOT ADB!");
        }
    });
    let fake = Fake::new(json!({}));
    let adb = fake.adb_with(AdbOptions::default());
    let adb = axihub_devicetools::Adb::new(adb.bundle().clone(), AdbOptions { port, ..AdbOptions::default() });
    let err = adb.ensure_server().await.unwrap_err();
    assert!(matches!(err, Error::ServerStart { .. }), "{err}");
}

#[tokio::test]
async fn a_slow_command_is_stopped_at_its_timeout() {
    // `adb pair` with a hanging device is simulated with a command the fake does not answer
    // quickly: an unsupported command exits at once, so use the shell on a missing device.
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let adb = fake.adb();
    // A 1 ms timeout always fires before a process can finish starting.
    let err = adb.command(&["devices"], Duration::from_millis(1)).await.unwrap_err();
    assert!(matches!(err, Error::Timeout { .. }), "{err}");
}

#[tokio::test]
async fn ensure_server_says_whether_it_started_the_server() {
    let fake = Fake::new(json!({}));
    let adb = fake.adb();
    // Nothing is listening yet: this call starts it.
    assert!(!adb.server_status().await.running);
    let first = adb.ensure_server().await.unwrap();
    assert!(first.running && first.started && !first.replaced, "{first:?}");
    // It is running now: found, not started. Status never claims to have started anything.
    let second = adb.ensure_server().await.unwrap();
    assert!(second.running && !second.started && !second.replaced, "{second:?}");
    assert!(!adb.server_status().await.started);
    // After it stops, the next call starts it again.
    adb.kill_server().await.unwrap();
    let third = adb.ensure_server().await.unwrap();
    assert!(third.started && !third.replaced);
    // A server somebody else started is found, not started, by another handle.
    let other = fake.adb();
    let found = other.ensure_server().await.unwrap();
    assert!(found.running && !found.started);
    // Serialised, for the desktop app.
    let j = serde_json::to_value(&first).unwrap();
    assert_eq!((j["started"].as_bool(), j["replaced"].as_bool()), (Some(true), Some(false)));
}

#[tokio::test]
async fn replacing_a_mismatched_server_is_reported_as_started_and_replaced() {
    let fake = Fake::new(json!({}));
    let mut theirs = std::process::Command::new(fake.path().join(exe_name("adb")))
        .args(["fork-server", "40"])
        .env("ANDROID_ADB_SERVER_PORT", fake.port.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_until(Duration::from_secs(5), || fake.server_version() == Some(40)).await);
    let adb = fake.adb_with(AdbOptions { on_version_mismatch: MismatchPolicy::Replace, ..AdbOptions::default() });
    let st = adb.ensure_server().await.unwrap();
    assert!(st.started && st.replaced, "{st:?}");
    assert_eq!(fake.server_version(), Some(41));
    let _ = theirs.wait();
}
