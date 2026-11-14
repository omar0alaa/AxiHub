mod common;

use common::*;
use serde_json::json;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Defect 2 from the device session: when the launcher was killed (by a timeout, say) the
/// scrcpy it had started lived on. The CLI is a real process using the library; it is killed
/// without any chance to clean up, and the scrcpy it started must go with it.
#[tokio::test]
async fn killing_the_host_process_does_not_orphan_scrcpy() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let mut cli = Command::new(env!("CARGO_BIN_EXE_axihub-dt"))
        .args(["--use-dir"])
        .arg(fake.path())
        .args(["--adb-port", &fake.port.to_string(), "mirror", "TAB1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let pid_file = fake.path().join("scrcpy.pid");
    assert!(wait_until(Duration::from_secs(15), || pid_file.exists() && !std::fs::read_to_string(&pid_file).unwrap_or_default().is_empty()).await, "the CLI never started scrcpy");
    let scrcpy_pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    assert!(pid_alive(scrcpy_pid), "scrcpy should be running while the host lives");

    // Hard kill: TerminateProcess on Windows, SIGKILL on Unix. No destructors, no cleanup.
    cli.kill().unwrap();
    let _ = cli.wait();

    assert!(
        wait_until(Duration::from_secs(5), || !pid_alive(scrcpy_pid)).await,
        "scrcpy (pid {scrcpy_pid}) was orphaned when its host was killed"
    );
}
