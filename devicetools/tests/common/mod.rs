#![allow(dead_code)]
//! Shared helpers for the integration tests: a temporary "bundle" made of the fake adb and
//! fake scrcpy (`axihub-fake-tools`, copied to the right names) plus a scenario file.

use axihub_devicetools::adb::{Adb, AdbOptions};
use axihub_devicetools::bundle::ToolBundle;
use axihub_devicetools::platform::WindowProbe;
use axihub_devicetools::session::WindowGeometry;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const FAKE_EXE: &str = env!("CARGO_BIN_EXE_axihub-fake-tools");

pub fn exe_name(base: &str) -> String {
    if cfg!(windows) { format!("{base}.exe") } else { base.to_string() }
}

/// A port nobody is listening on, never handed out twice in this test process.
pub fn free_port() -> u16 {
    static USED: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
    loop {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        let mut used = USED.lock().unwrap();
        if !used.contains(&port) {
            used.push(port);
            return port;
        }
    }
}

pub struct Fake {
    pub dir: tempfile::TempDir,
    pub port: u16,
}

impl Fake {
    pub fn new(scenario: Value) -> Fake {
        let dir = tempfile::tempdir().unwrap();
        for name in ["adb", "scrcpy"] {
            std::fs::copy(FAKE_EXE, dir.path().join(exe_name(name))).unwrap();
        }
        std::fs::write(dir.path().join("scrcpy-server"), b"fake server").unwrap();
        let f = Fake { dir, port: free_port() };
        f.set(scenario);
        f
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn set(&self, scenario: Value) {
        std::fs::write(self.path().join("fake.json"), serde_json::to_vec_pretty(&scenario).unwrap()).unwrap();
    }

    pub fn scenario(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.path().join("fake.json")).unwrap()).unwrap()
    }

    pub fn bundle(&self) -> ToolBundle {
        ToolBundle::from_existing_dir(self.path()).unwrap()
    }

    pub fn adb(&self) -> Adb {
        Adb::new(self.bundle(), AdbOptions { port: self.port, timeout: Duration::from_secs(10), ..AdbOptions::default() })
    }

    pub fn adb_with(&self, opts: AdbOptions) -> Adb {
        Adb::new(self.bundle(), AdbOptions { port: self.port, ..opts })
    }

    pub fn probe(&self) -> Arc<dyn WindowProbe> {
        Arc::new(FakeProbe { dir: self.path().to_path_buf() })
    }

    /// Lines of what the fake adb was asked to do.
    pub fn adb_log(&self) -> Vec<String> {
        std::fs::read_to_string(self.path().join("adb.log"))
            .map(|t| t.lines().map(|l| l.to_string()).collect())
            .unwrap_or_default()
    }

    pub fn scrcpy_args(&self, pid: u32) -> Vec<String> {
        std::fs::read_to_string(self.path().join(format!("scrcpy-{pid}.args")))
            .map(|t| t.lines().map(|l| l.to_string()).collect())
            .unwrap_or_default()
    }

    /// The value of `SCRCPY_ICON_DIR` the fake scrcpy with this pid started with (`None`: not set).
    pub fn scrcpy_icon_dir(&self, pid: u32) -> Option<String> {
        std::fs::read_to_string(self.path().join(format!("scrcpy-{pid}.icondir"))).ok().filter(|s| !s.is_empty())
    }

    pub fn server_version(&self) -> Option<u32> {
        query_server(self.port)
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        kill_server(self.port);
    }
}

pub fn query_server(port: u16) -> Option<u32> {
    let mut s = TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_millis(500)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    s.write_all(b"000chost:version").ok()?;
    let mut buf = [0u8; 12];
    s.read_exact(&mut buf).ok()?;
    u32::from_str_radix(std::str::from_utf8(&buf[8..12]).ok()?, 16).ok()
}

pub fn kill_server(port: u16) {
    if let Ok(mut s) = TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_millis(300)) {
        let _ = s.write_all(b"0009host:kill");
        let mut b = [0u8; 4];
        let _ = s.read(&mut b);
    }
}

/// Window probe for the fake scrcpy: it "shows a window" by writing `scrcpy-<pid>.window`, and
/// "closes politely" when `scrcpy-<pid>.close` appears.
pub struct FakeProbe {
    pub dir: PathBuf,
}

impl WindowProbe for FakeProbe {
    fn geometry(&self, pid: u32) -> Option<WindowGeometry> {
        let t = std::fs::read_to_string(self.dir.join(format!("scrcpy-{pid}.window"))).ok()?;
        let v: Vec<i64> = t.split_whitespace().filter_map(|p| p.parse().ok()).collect();
        if v.len() != 4 {
            return None;
        }
        Some(WindowGeometry { x: v[0] as i32, y: v[1] as i32, width: v[2] as u32, height: v[3] as u32 })
    }

    fn request_close(&self, pid: u32) -> bool {
        std::fs::write(self.dir.join(format!("scrcpy-{pid}.close")), b"1").is_ok()
    }

    /// "Raises" the window by writing `scrcpy-<pid>.front`; only a process that has a window.
    fn bring_to_front(&self, pid: u32) -> bool {
        self.geometry(pid).is_some() && std::fs::write(self.dir.join(format!("scrcpy-{pid}.front")), b"1").is_ok()
    }
}

#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

#[cfg(unix)]
pub fn pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

pub async fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut f: F) -> bool {
    let t = Instant::now();
    while t.elapsed() < timeout {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    f()
}

pub const ID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A normal online device with properties like the OnePlus phone.
pub fn phone(serial: &str) -> Value {
    json!({
        "serial": serial,
        "props": {
            "ro.product.manufacturer": "OnePlus",
            "ro.product.model": "PJE110",
            "ro.product.name": "PJE110",
            "ro.build.version.release": "16",
            "ro.build.version.sdk": "36",
            "ro.serialno": "0a1b2c3d"
        },
        "ip": ["10.0.0.27"],
        "wifi": "1"
    })
}

pub fn tablet(serial: &str) -> Value {
    json!({
        "serial": serial,
        "props": {
            "ro.product.manufacturer": "HUAWEI",
            "ro.product.model": "SLG-W09",
            "ro.build.version.release": "12",
            "ro.build.version.sdk": "31",
            "ro.serialno": serial,
            "hw_sc.build.platform.version": "4.3.0",
            "hw_sc.build.os.enable": "true"
        },
        "ip": ["10.0.0.85"],
        "wifi": "0"
    })
}
