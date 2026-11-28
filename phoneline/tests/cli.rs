//! The command-line tool against the fake: a whole scripted call through `watch`, one-shot
//! commands, JSON output and exit codes.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn cli() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_axihub-phoneline"));
    c.env_remove("AXIHUB_PHONELINE");
    c
}

fn run_with_input(args: &[&str], input: &str) -> Output {
    let mut child = cli().args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn a_whole_call_scripted_through_watch() {
    let script = "\
register
connect
ring +15550100 Test caller
answer
route phone
route pc
mute
hangup
dial +15550100
remote-answer
hangup
quit
";
    let o = run_with_input(&["--fake", "watch"], script);
    let out = text(&o);
    assert!(o.status.success(), "{out}");
    for want in [
        "EVENT phone changed: Pixel phone -> Registered",
        "EVENT phone changed: Pixel phone -> Connecting",
        "EVENT phone changed: Pixel phone -> Connected",
        "(fake) ringing: fake-call-1",
        "Incoming  from Test caller (+15550100)",
        "Talking  from Test caller (+15550100)  audio: this computer",
        "audio: the phone",
        "muted: yes",
        "Ended",
        "Dialing  to +15550100",
        "(fake) the other party answered",
        "EVENT calls: none",
    ] {
        assert!(out.contains(want), "missing {want:?} in:\n{out}");
    }
}

#[test]
fn one_shot_commands_and_json() {
    let o = cli().args(["--fake=ready", "--json", "list"]).output().unwrap();
    assert!(o.status.success());
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v[0]["state"], "connected");
    assert_eq!(v[0]["address"], "AA:BB:CC:00:11:22");

    let o = cli().args(["--fake", "--phone", "aabbcc001122", "status"]).output().unwrap();
    assert!(text(&o).contains("not_registered"), "{}", text(&o));
}

#[test]
fn errors_are_plain_and_have_exit_codes() {
    let o = cli().args(["--fake=no-identity", "register"]).output().unwrap();
    assert_eq!(o.status.code(), Some(3));
    assert!(text(&o).contains("without its Windows package identity"), "{}", text(&o));

    let o = cli().args(["--fake=no-phones", "status"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(text(&o).contains("Pair the phone"));

    let o = cli().args(["--fake=held-by-other-app", "register"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o).contains("Phone Link"));

    let o = cli().args(["--fake=ready", "answer"]).output().unwrap();
    assert!(text(&o).contains("There is no ringing call on Pixel phone."));

    let o = cli().args(["--fake=nope", "list"]).output().unwrap();
    assert!(!o.status.success());
    assert!(text(&o).contains("no fake scenario"));
}

#[test]
fn the_environment_variable_selects_the_fake() {
    let o = cli().env("AXIHUB_PHONELINE", "fake:two-phones").args(["list"]).output().unwrap();
    let out = text(&o);
    assert!(out.contains("Pixel phone") && out.contains("Work phone"), "{out}");
}

#[test]
fn through_the_helper_process() {
    let host = env!("CARGO_BIN_EXE_axihub-phoneline-host");
    let o = cli().args(["--helper", host, "--fake=ready", "calls"]).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("no calls"));
}

#[test]
fn scenarios_are_listed() {
    let o = cli().args(["scenarios"]).output().unwrap();
    assert!(text(&o).contains("held-by-other-app"));
}
