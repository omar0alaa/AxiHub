//! Test helper: a fake `adb` and a fake `scrcpy` in one executable.
//!
//! The integration tests copy this executable to `adb(.exe)` and `scrcpy(.exe)` inside a
//! temporary "bundle" directory. It decides which program it is from its own file name and
//! reads its scenario from `fake.json` next to itself, so tests running in parallel in
//! different directories never interfere.
//!
//! The fake adb reproduces the behaviours that matter for the library's guarantees: a real
//! adb server process that answers `host:version` on the server port, a server that is started
//! with the caller's stdio handles inherited (the cause of the spike's hang), and the habit of
//! killing a server whose protocol version differs from the client's.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Default, Clone)]
struct Scenario {
    #[serde(default = "d41")]
    client_protocol: u32,
    /// Protocol the daemon reports when this fake starts one.
    #[serde(default = "d41")]
    server_protocol: u32,
    #[serde(default)]
    devices: Vec<Dev>,
    #[serde(default)]
    mdns: Vec<[String; 3]>,
    #[serde(default = "dtrue")]
    mdns_available: bool,
    #[serde(default)]
    pair_code: String,
    #[serde(default)]
    scrcpy: ScrcpyScenario,
}

fn d41() -> u32 {
    41
}
fn dtrue() -> bool {
    true
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Dev {
    serial: String,
    #[serde(default = "device_state")]
    state: String,
    #[serde(default)]
    props: BTreeMap<String, String>,
    #[serde(default)]
    ip: Vec<String>,
    #[serde(default)]
    files: BTreeMap<String, String>,
    /// package -> versionName
    #[serde(default)]
    packages: BTreeMap<String, String>,
    /// "ok" | "coloros" | "notdeclared"
    #[serde(default)]
    grant: String,
    #[serde(default)]
    granted: bool,
    #[serde(default)]
    wifi: String,
    /// (pid, name)
    #[serde(default)]
    processes: Vec<(u32, String)>,
    /// Whether starting the worker really produces a process (the class exists).
    #[serde(default)]
    worker_class: bool,
}

fn device_state() -> String {
    "device".into()
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct ScrcpyScenario {
    /// Milliseconds before the "window" appears.
    #[serde(default = "d150")]
    window_delay_ms: u64,
    /// Exit by itself after this many ms (0 = never) with `exit_code`.
    #[serde(default)]
    exit_after_ms: u64,
    #[serde(default)]
    exit_code: i32,
    /// Fail at start with "Could not find any ADB device".
    #[serde(default)]
    fail_no_device: bool,
    /// Fail when started in mouse (uhid) mode.
    #[serde(default)]
    fail_in_mouse_mode: bool,
    #[serde(default)]
    capture_error: bool,
    /// Do not react to the polite close request, so the library has to kill it.
    #[serde(default)]
    ignore_close: bool,
    /// Never show a window.
    #[serde(default)]
    no_window: bool,
}

fn d150() -> u64 {
    150
}

fn main() {
    let exe = std::env::current_exe().expect("exe path");
    let stem = exe.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let dir = exe.parent().expect("dir").to_path_buf();
    match stem.as_str() {
        "adb" => adb(&dir),
        "scrcpy" => scrcpy(&dir),
        _ => {
            eprintln!("axihub-fake-tools: copy me to adb or scrcpy inside a directory with fake.json");
            std::process::exit(2);
        }
    }
}

fn load(dir: &Path) -> Scenario {
    std::fs::read_to_string(dir.join("fake.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, s: &Scenario) {
    let _ = std::fs::write(dir.join("fake.json"), serde_json::to_vec_pretty(s).unwrap());
}

fn log(dir: &Path, file: &str, line: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(file)) {
        let _ = writeln!(f, "{line}");
    }
}

// ---------------------------------------------------------------------------------------
// adb
// ---------------------------------------------------------------------------------------

fn server_port() -> u16 {
    std::env::var("ANDROID_ADB_SERVER_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(5037)
}

fn query_server(port: u16) -> Option<u32> {
    let mut s = TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_millis(500)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    s.write_all(b"000chost:version").ok()?;
    let mut buf = [0u8; 12];
    s.read_exact(&mut buf).ok()?;
    u32::from_str_radix(std::str::from_utf8(&buf[8..12]).ok()?, 16).ok()
}

fn kill_server(port: u16) {
    if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
        let _ = s.write_all(b"0009host:kill");
        let mut b = [0u8; 4];
        let _ = s.read(&mut b);
    }
    let t = Instant::now();
    while query_server(port).is_some() && t.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Start the daemon the way real adb does: a child that inherits our stdio.
fn start_daemon(dir: &Path, port: u16, protocol: u32) {
    let exe = dir.join(std::env::current_exe().unwrap().file_name().unwrap());
    let _ = Command::new(exe)
        .arg("fork-server")
        .arg(protocol.to_string())
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn();
    let t = Instant::now();
    while query_server(port).is_none() && t.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The lines of `adb devices -l` for the scenario's devices (no header).
fn device_lines(sc: &Scenario) -> Vec<String> {
    sc.devices
        .iter()
        .map(|d| {
            let model = d.props.get("ro.product.model").map(|m| m.replace('-', "_")).unwrap_or_else(|| "FAKE".into());
            let state = if d.state == "no permissions" { "no permissions; see [http://developer.android.com/tools/device.html]".to_string() } else { d.state.clone() };
            if d.state == "device" {
                format!("{:<22} device product:{model} model:{model} device:fake transport_id:1", d.serial)
            } else {
                format!("{:<22} {state} transport_id:2", d.serial)
            }
        })
        .collect()
}

fn daemon(dir: &Path, port: u16, protocol: u32) {
    let Ok(l) = TcpListener::bind(("127.0.0.1", port)) else { std::process::exit(1) };
    let _ = l.set_nonblocking(true);
    let t = Instant::now();
    // Safety net: never outlive a test run by long.
    while t.elapsed() < Duration::from_secs(90) {
        match l.accept() {
            Ok((mut s, _)) => {
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let mut buf = [0u8; 64];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                if req.contains("host:version") {
                    let _ = s.write_all(format!("OKAY0004{protocol:04x}").as_bytes());
                } else if req.contains("host:devices-l") {
                    // What the real server answers: OKAY, the length in four hex digits, the list.
                    let body: String = device_lines(&load(dir)).iter().map(|l| format!("{l}\n")).collect();
                    let _ = s.write_all(format!("OKAY{:04x}{body}", body.len()).as_bytes());
                } else if req.contains("host:kill") {
                    let _ = s.write_all(b"OKAY");
                    return;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn adb(dir: &Path) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log(dir, "adb.log", &args.join(" "));
    let sc = load(dir);
    let port = server_port();

    match args.first().map(|s| s.as_str()) {
        Some("version") => {
            println!("Android Debug Bridge version 1.0.{}\nVersion 37.0.1-fake\nInstalled as {}\nRunning on fake", sc.client_protocol, dir.join("adb").display());
            return;
        }
        Some("fork-server") => {
            let proto = args.get(1).and_then(|p| p.parse().ok()).unwrap_or(41);
            daemon(dir, port, proto);
            return;
        }
        Some("kill-server") => {
            kill_server(port);
            return;
        }
        Some("start-server") => {
            match query_server(port) {
                Some(v) if v == sc.client_protocol => {}
                Some(v) => {
                    eprintln!("adb server version ({v}) doesn't match this client ({}); killing...", sc.client_protocol);
                    kill_server(port);
                    start_daemon(dir, port, sc.server_protocol);
                }
                None => start_daemon(dir, port, sc.server_protocol),
            }
            return;
        }
        _ => {}
    }

    // Every other command makes sure a server exists, like real adb, and starts one itself
    // (with inherited stdio) if there is none.
    match query_server(port) {
        Some(v) if v != sc.client_protocol => {
            eprintln!("adb server version ({v}) doesn't match this client ({}); killing...", sc.client_protocol);
            kill_server(port);
            start_daemon(dir, port, sc.server_protocol);
        }
        Some(_) => {}
        None => {
            eprintln!("* daemon not running; starting now at tcp:{port}");
            start_daemon(dir, port, sc.server_protocol);
            eprintln!("* daemon started successfully");
        }
    }

    let mut sc = sc;
    let mut rest = &args[..];
    let mut serial: Option<String> = None;
    if rest.first().map(|s| s.as_str()) == Some("-s") {
        serial = rest.get(1).cloned();
        rest = &rest[2.min(rest.len())..];
    }
    match rest.first().map(|s| s.as_str()) {
        Some("devices") => {
            println!("List of devices attached");
            for l in device_lines(&sc) {
                println!("{l}");
            }
            println!();
        }
        Some("mdns") => match rest.get(1).map(|s| s.as_str()) {
            Some("check") => {
                if sc.mdns_available {
                    println!("mdns daemon version [Openscreen discovery 0.0.0]");
                } else {
                    println!("ERROR: mdns discovery unavailable");
                    std::process::exit(1);
                }
            }
            _ => {
                println!("List of discovered mdns services");
                for [n, k, a] in &sc.mdns {
                    println!("{n}\t{k}\t{a}");
                }
            }
        },
        Some("pair") => {
            let code = rest.get(2).cloned().unwrap_or_default();
            if !sc.pair_code.is_empty() && code == sc.pair_code {
                println!("Successfully paired to {} [guid=adb-FAKE-xyz]", rest.get(1).cloned().unwrap_or_default());
            } else {
                println!("Failed: Wrong password or connection was dropped");
                std::process::exit(1);
            }
        }
        Some("connect") => {
            let a = rest.get(1).cloned().unwrap_or_default();
            if sc.devices.iter().any(|d| d.serial == a) || sc.mdns.iter().any(|m| m[2] == a) {
                println!("connected to {a}");
            } else {
                println!("failed to connect to '{a}': Connection refused");
            }
        }
        Some("disconnect") => println!("disconnected {}", rest.get(1).cloned().unwrap_or_default()),
        Some("shell") => {
            let cmd = rest[1..].join(" ");
            let Some(serial) = serial else {
                eprintln!("error: more than one device/emulator");
                std::process::exit(1);
            };
            let Some(i) = sc.devices.iter().position(|d| d.serial == serial) else {
                eprintln!("error: device '{serial}' not found");
                std::process::exit(1);
            };
            match sc.devices[i].state.as_str() {
                "unauthorized" => {
                    eprintln!("error: device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set");
                    std::process::exit(1);
                }
                "offline" => {
                    eprintln!("error: device offline");
                    std::process::exit(1);
                }
                _ => {}
            }
            let code = shell(&mut sc.devices[i], &cmd);
            save(dir, &sc);
            std::process::exit(code);
        }
        other => {
            eprintln!("fake adb: unsupported command {other:?}");
            std::process::exit(1);
        }
    }
}

/// Must be the same text as `WIRELESS_PROBE` in the library's `wireless.rs`.
const WIRELESS_PROBE: &str = "echo \"$(getprop hw_sc.build.platform.version)|$(getprop hw_sc.build.os.enable)|$(getprop ro.build.version.sdk)|$(settings get global adb_wifi_enabled)\"";

const WORKER_START: &str = "CLASSPATH=$(pm path dev.axihub | head -n1 | cut -d: -f2) nohup app_process / --nice-name=axihub-worker dev.axihub.worker.WorkerMain >/dev/null 2>&1 &";

fn shell(d: &mut Dev, cmd: &str) -> i32 {
    if cmd.starts_with("getprop;") {
        for (k, v) in &d.props {
            println!("[{k}]: [{v}]");
        }
        println!("@@AXIHUB-IP@@");
        for (n, ip) in d.ip.iter().enumerate() {
            println!("{}: wlan{n}    inet {ip}/24 brd 0.0.0.0 scope global wlan{n}\\       valid_lft forever preferred_lft forever", n + 2);
        }
        0
    } else if cmd == "ps -A -o PID,NAME" {
        println!("  PID NAME");
        println!("    1 init");
        for (pid, name) in &d.processes {
            println!("{pid:5} {name}");
        }
        0
    } else if cmd == "pm path dev.axihub" {
        if d.packages.contains_key("dev.axihub") {
            println!("package:/data/app/fake/dev.axihub-1/base.apk");
        }
        0
    } else if let Some(path) = cmd.strip_prefix("cat ") {
        match d.files.get(path) {
            Some(c) => {
                print!("{c}");
                0
            }
            None => {
                eprintln!("cat: {path}: No such file or directory");
                1
            }
        }
    } else if cmd == WIRELESS_PROBE {
        let p = |k: &str| d.props.get(k).cloned().unwrap_or_default();
        println!(
            "{}|{}|{}|{}",
            p("hw_sc.build.platform.version"),
            p("hw_sc.build.os.enable"),
            p("ro.build.version.sdk"),
            if d.wifi.is_empty() { "null" } else { &d.wifi }
        );
        0
    } else if cmd == "settings get global adb_wifi_enabled" {
        println!("{}", if d.wifi.is_empty() { "null" } else { &d.wifi });
        0
    } else if cmd == "pm grant dev.axihub android.permission.WRITE_SECURE_SETTINGS" {
        match d.grant.as_str() {
            "coloros" => {
                eprintln!("Exception occurred while executing 'grant':\njava.lang.SecurityException: Neither user 2000 nor current process has android.permission.GRANT_RUNTIME_PERMISSIONS.");
                1
            }
            "notdeclared" => {
                eprintln!("Exception occurred while executing 'grant':\njava.lang.SecurityException: Package dev.axihub has not requested permission android.permission.WRITE_SECURE_SETTINGS");
                1
            }
            _ if !d.packages.contains_key("dev.axihub") => {
                eprintln!("Exception occurred while executing 'grant':\njava.lang.IllegalArgumentException: Unknown package: dev.axihub");
                1
            }
            _ => {
                d.granted = true;
                0
            }
        }
    } else if cmd == "dumpsys package dev.axihub | grep -m1 versionName" {
        if let Some(v) = d.packages.get("dev.axihub") {
            println!("    versionName={v}");
        }
        0
    } else if cmd == "dumpsys package dev.axihub" {
        println!("    runtime permissions:");
        println!("      android.permission.WRITE_SECURE_SETTINGS: granted={}", d.granted);
        0
    } else if cmd == WORKER_START {
        if d.worker_class && d.packages.contains_key("dev.axihub") && !d.processes.iter().any(|(_, n)| n == "axihub-worker") {
            d.processes.push((4242, "axihub-worker".into()));
        }
        0
    } else if let Some(pids) = cmd.strip_prefix("kill ") {
        let pids: Vec<u32> = pids.split_whitespace().filter_map(|p| p.parse().ok()).collect();
        d.processes.retain(|(p, _)| !pids.contains(p));
        0
    } else {
        eprintln!("/system/bin/sh: fake: unsupported: {cmd}");
        127
    }
}

// ---------------------------------------------------------------------------------------
// scrcpy
// ---------------------------------------------------------------------------------------

fn arg_value(args: &[String], key: &str) -> Option<String> {
    let p = format!("{key}=");
    args.iter().find_map(|a| a.strip_prefix(&p).map(|v| v.to_string()))
}

fn scrcpy(dir: &Path) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sc = load(dir).scrcpy;
    let pid = std::process::id();
    let marker = |ext: &str| -> PathBuf { dir.join(format!("scrcpy-{pid}.{ext}")) };
    let _ = std::fs::write(marker("args"), args.join("\n"));
    // The icon folder scrcpy was told about (empty when it was not set).
    let _ = std::fs::write(marker("icondir"), std::env::var("SCRCPY_ICON_DIR").unwrap_or_default());
    let _ = std::fs::write(dir.join("scrcpy.pid"), pid.to_string());
    log(dir, "scrcpy.log", &format!("start {pid} {}", args.join(" ")));
    println!("scrcpy 5.0.1 <fake>");
    println!("INFO: ADB device found:");
    let out = |s: &str| {
        println!("{s}");
        let _ = std::io::stdout().flush();
    };
    let mouse_mode = args.iter().any(|a| a == "--mouse=uhid");
    if sc.fail_no_device {
        eprintln!("ERROR: Could not find any ADB device");
        std::process::exit(1);
    }
    if sc.fail_in_mouse_mode && mouse_mode {
        eprintln!("ERROR: Server connection failed");
        std::process::exit(1);
    }
    out("[server] INFO: Device: [Fake] Fake Device (Android 12)");
    if sc.capture_error {
        eprintln!("[server] ERROR: Capture/encoding error: java.lang.IllegalArgumentException");
        eprintln!("[server] ERROR:     at com.genymobile.scrcpy.video.SurfaceCapture.start(SurfaceCapture.java:1)");
    }
    let start = Instant::now();
    let mut window_up = false;
    loop {
        let el = start.elapsed();
        if !window_up && !sc.no_window && el >= Duration::from_millis(sc.window_delay_ms) {
            window_up = true;
            let (x, y, w, h) = (
                arg_value(&args, "--window-x").unwrap_or("100".into()),
                arg_value(&args, "--window-y").unwrap_or("100".into()),
                arg_value(&args, "--window-width").unwrap_or("300".into()),
                arg_value(&args, "--window-height").unwrap_or("650".into()),
            );
            let _ = std::fs::write(marker("window"), format!("{x} {y} {w} {h}"));
            out("INFO: Renderer: fake");
        }
        if marker("close").exists() && !sc.ignore_close {
            let _ = std::fs::remove_file(marker("window"));
            std::process::exit(0);
        }
        if sc.exit_after_ms > 0 && el >= Duration::from_millis(sc.exit_after_ms) {
            let _ = std::fs::remove_file(marker("window"));
            std::process::exit(sc.exit_code);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
