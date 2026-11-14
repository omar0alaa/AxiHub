//! The Screen feature's own settings and memory, kept by the shell (the core knows nothing about
//! adb): `screen.json` in the shell's config folder (`%APPDATA%\dev.axihub.desktop` on Windows),
//! or in `<AXIHUB_DATA_DIR>\shell` for a test copy.
//!
//! - App-wide: which adb server to use, and whether to start the clipboard worker by itself.
//! - Per paired device: the last input mode, sound and screen-off choices and window placement,
//!   the adb serials this computer has matched to it, and a few facts (Android version,
//!   HarmonyOS, whether wireless debugging was ever used) to suggest the right way to connect.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use axihub_devicetools::{InputMode, WindowGeometry};
use serde::{Deserialize, Serialize};

/// The default adb server port, shared by every adb on the computer.
pub const SHARED_ADB_PORT: u16 = 5037;
/// AxiHub's own adb server port, when the user chooses to keep it separate.
pub const OWN_ADB_PORT: u16 = 5038;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdbServerMode {
    /// Port 5037, the server every adb and Android tool on the computer uses (the default).
    #[default]
    Shared,
    /// Port 5038, AxiHub's alone.
    Own,
}

impl AdbServerMode {
    pub fn port(self) -> u16 {
        match self {
            AdbServerMode::Shared => SHARED_ADB_PORT,
            AdbServerMode::Own => OWN_ADB_PORT,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub adb_server: AdbServerMode,
    /// Start a paired device's clipboard worker as soon as it is reachable over adb.
    pub worker_autostart: bool,
    /// By paired device ID.
    pub devices: BTreeMap<String, DevicePrefs>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePrefs {
    pub input_mode: Option<InputMode>,
    pub audio: Option<bool>,
    pub turn_screen_off: Option<bool>,
    /// The mirror window's drawable area when it was last open, in physical pixels.
    pub window: Option<WindowGeometry>,
    /// `ro.serialno` values matched to this device.
    pub hardware_serials: Vec<String>,
    /// adb serials (USB serials and wireless-debugging mDNS names) matched to this device.
    pub serials: Vec<String>,
    /// The user chose the match (rather than the identity file or an address).
    pub manual: bool,
    pub facts: Option<DeviceFacts>,
}

impl DevicePrefs {
    pub fn input_mode(&self) -> InputMode {
        self.input_mode.unwrap_or(InputMode::Touch)
    }
    pub fn audio(&self) -> bool {
        self.audio.unwrap_or(true)
    }
    pub fn turn_screen_off(&self) -> bool {
        self.turn_screen_off.unwrap_or(false)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceFacts {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub android_version: Option<String>,
    pub api_level: Option<u32>,
    /// HarmonyOS (no wireless debugging); `None` until checked.
    pub harmony: Option<bool>,
    pub wireless_seen: bool,
    pub usb_seen: bool,
}

pub fn load(path: &Path) -> Prefs {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("axihub: screen: {} is not valid ({e}); starting from defaults", path.display());
            Prefs::default()
        }),
        Err(_) => Prefs::default(),
    }
}

/// Written to a temporary file first and renamed, so a crash never leaves half a file.
pub fn save(path: &Path, prefs: &Prefs) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
    let tmp: PathBuf = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("could not replace {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("axihub-screen-prefs-{}", std::process::id()));
        let path = dir.join("screen.json");
        assert_eq!(load(&path), Prefs::default());
        let mut p = Prefs { worker_autostart: true, adb_server: AdbServerMode::Own, ..Default::default() };
        p.devices.insert(
            "ab".into(),
            DevicePrefs {
                input_mode: Some(InputMode::Mouse),
                window: Some(WindowGeometry { x: -10, y: 20, width: 400, height: 860 }),
                serials: vec!["TABLET0SERIAL001".into()],
                ..Default::default()
            },
        );
        save(&path, &p).unwrap();
        assert_eq!(load(&path), p);
        // Unknown and missing fields are tolerated.
        std::fs::write(&path, r#"{"worker_autostart":true,"later":1,"devices":{"x":{"audio":false}}}"#).unwrap();
        let q = load(&path);
        assert!(q.worker_autostart);
        assert_eq!(q.adb_server, AdbServerMode::Shared);
        assert!(!q.devices["x"].audio());
        assert_eq!(q.devices["x"].input_mode(), InputMode::Touch);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path), Prefs::default());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(AdbServerMode::Shared.port(), 5037);
        assert_eq!(AdbServerMode::Own.port(), 5038);
    }
}
