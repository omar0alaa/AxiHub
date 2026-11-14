//! Keeping wireless debugging on: reading whether it is on, and granting the AxiHub app the
//! permission it needs to switch it back on by itself. (The Android side is not part of this
//! crate.)

use crate::adb::Adb;
use crate::error::Result;
use crate::identity::APP_PACKAGE;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const WRITE_SECURE_SETTINGS: &str = "android.permission.WRITE_SECURE_SETTINGS";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "detail", rename_all = "snake_case")]
pub enum WirelessDebugging {
    Enabled,
    /// Switched off. Only reported for a device that has the feature (see `Unsupported`).
    Disabled,
    /// The device has no Android Wireless debugging, so it is neither on nor off and cannot be
    /// switched on: HarmonyOS (the HUAWEI tablet: the setting `adb_wifi_enabled` reads `0` and
    /// writing it changes nothing) or Android older than 11. The text says which and why.
    Unsupported(String),
    /// The setting could not be read, or has a value we do not know.
    Unknown(String),
}

/// Whether a device has Android's Wireless debugging (pairing code, `adb connect`), worked out
/// from what it reports about itself, without changing any setting on it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "support", content = "reason", rename_all = "snake_case")]
pub enum WirelessSupport {
    /// Android 11 (API 30) or newer and not HarmonyOS: the feature exists. (Whether it is
    /// switched on is [`Adb::wireless_debugging_state`].)
    Supported,
    /// No Wireless debugging; the text says why.
    Unsupported(String),
    /// Not known (the device's properties were not read, or it did not report an API level).
    #[default]
    Unknown,
}

/// Whether the properties say HarmonyOS: `hw_sc.build.platform.version` is set (what the HUAWEI
/// tablet shows), unless `hw_sc.build.os.enable` is present and `false`. That second property
/// is an unverified guard: it is meant to keep EMUI (Huawei's Android skin, which may carry the
/// first one too) from being taken for HarmonyOS. Reading properties changes nothing; the other
/// possible test, writing `adb_wifi_enabled` and reading it back, would change the device and is
/// not done.
pub fn detect_harmonyos(props: &HashMap<String, String>) -> bool {
    let get = |k: &str| props.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
    get("hw_sc.build.platform.version").is_some() && !get("hw_sc.build.os.enable").is_some_and(|v| v.eq_ignore_ascii_case("false"))
}

/// Android 11 (API 30) introduced Wireless debugging.
const WIRELESS_DEBUGGING_API: u32 = 30;

pub fn wireless_support(harmonyos: bool, api_level: Option<u32>) -> WirelessSupport {
    if harmonyos {
        return WirelessSupport::Unsupported(
            "HarmonyOS has no wireless debugging: the setting exists but switching it does nothing. Use a USB cable.".into(),
        );
    }
    match api_level {
        Some(api) if api < WIRELESS_DEBUGGING_API => WirelessSupport::Unsupported(format!(
            "this Android version (API {api}) is older than Android 11, which introduced wireless debugging. Use a USB cable."
        )),
        Some(_) => WirelessSupport::Supported,
        None => WirelessSupport::Unknown,
    }
}

/// One read-only shell command: the properties that decide support, then the setting itself,
/// separated by `|`.
const WIRELESS_PROBE: &str = "echo \"$(getprop hw_sc.build.platform.version)|$(getprop hw_sc.build.os.enable)|$(getprop ro.build.version.sdk)|$(settings get global adb_wifi_enabled)\"";

/// Turn the output of [`WIRELESS_PROBE`] into the state. Pure, so it is testable without a device.
pub fn classify_wireless_probe(text: &str) -> WirelessDebugging {
    let parts: Vec<&str> = text.trim().splitn(4, '|').collect();
    let [platform, os_enable, sdk, setting] = parts[..] else {
        return WirelessDebugging::Unknown(format!("unexpected reply: {}", text.trim()));
    };
    let mut props = HashMap::new();
    props.insert("hw_sc.build.platform.version".to_string(), platform.to_string());
    props.insert("hw_sc.build.os.enable".to_string(), os_enable.to_string());
    if let WirelessSupport::Unsupported(reason) = wireless_support(detect_harmonyos(&props), sdk.trim().parse().ok()) {
        return WirelessDebugging::Unsupported(reason);
    }
    match setting.trim() {
        "1" => WirelessDebugging::Enabled,
        "0" => WirelessDebugging::Disabled,
        "" | "null" => WirelessDebugging::Unknown("the setting has no value".into()),
        other => WirelessDebugging::Unknown(other.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum GrantOutcome {
    Granted,
    /// The system refused the grant from the shell. `message` says what to switch on.
    NeedsDeveloperOption { message: String },
    AppNotInstalled { message: String },
    /// The installed app does not declare the permission in its manifest.
    PermissionNotDeclared { message: String },
    Failed { message: String },
}

pub const COLOROS_GRANT_MESSAGE: &str = "This device refused to let the computer grant the permission (the error mentions GRANT_RUNTIME_PERMISSIONS). On ColorOS / OnePlus (and some other manufacturers' Android) this needs a Developer option: open Settings > Developer options and turn on 'Disable permission monitoring' (newer versions may call it 'Disable system optimization'; on Xiaomi it is 'USB debugging (Security settings)'). Restart the device if it asks, reconnect it, and try again.";

/// Interpret the output of `pm grant`. Pure, so it is testable without a device.
pub fn classify_grant_output(success: bool, text: &str) -> GrantOutcome {
    let t = text.trim();
    let low = t.to_lowercase();
    // The "not declared" error is also a SecurityException that names the permission, so it
    // has to be recognised before the ColorOS refusal.
    if low.contains("has not requested permission") {
        GrantOutcome::PermissionNotDeclared {
            message: format!("The installed AxiHub app does not declare {WRITE_SECURE_SETTINGS}; install a version that does."),
        }
    } else if low.contains("unknown package") || low.contains("is not installed") {
        GrantOutcome::AppNotInstalled { message: format!("The AxiHub app ({APP_PACKAGE}) is not installed on this device.") }
    } else if low.contains("grant_runtime_permissions")
        || (low.contains("securityexception") && (low.contains("write_secure_settings") || low.contains("permission denial") || low.contains("neither user")))
    {
        GrantOutcome::NeedsDeveloperOption { message: COLOROS_GRANT_MESSAGE.to_string() }
    } else if success && t.is_empty() {
        GrantOutcome::Granted
    } else {
        GrantOutcome::Failed { message: if t.is_empty() { "pm grant failed without a message".into() } else { t.to_string() } }
    }
}

impl Adb {
    /// Whether wireless debugging is switched on (`settings get global adb_wifi_enabled`), or
    /// that the device has none ([`WirelessDebugging::Unsupported`]: HarmonyOS, Android older
    /// than 11). Needs an existing adb connection to the device; reads only, changes nothing.
    pub async fn wireless_debugging_state(&self, serial: &str) -> Result<WirelessDebugging> {
        let o = self.shell_default(serial, WIRELESS_PROBE).await?;
        if !o.success {
            return Ok(WirelessDebugging::Unknown(o.stderr.trim().to_string()));
        }
        Ok(classify_wireless_probe(&o.stdout))
    }

    /// Try to grant the AxiHub app `WRITE_SECURE_SETTINGS`, which lets it switch wireless
    /// debugging back on. Never changes anything else.
    pub async fn grant_write_secure_settings(&self, serial: &str) -> Result<GrantOutcome> {
        let o = self.shell_default(serial, &format!("pm grant {APP_PACKAGE} {WRITE_SECURE_SETTINGS}")).await?;
        Ok(classify_grant_output(o.success, &format!("{}\n{}", o.stdout, o.stderr)))
    }

    /// Whether the permission is currently granted to the app (`None` if it cannot tell).
    pub async fn secure_settings_granted(&self, serial: &str) -> Result<Option<bool>> {
        let o = self.shell_default(serial, &format!("dumpsys package {APP_PACKAGE}")).await?;
        for line in o.stdout.lines() {
            let l = line.trim();
            if l.starts_with(WRITE_SECURE_SETTINGS) {
                return Ok(Some(l.contains("granted=true")));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn harmonyos_is_recognised_from_the_platform_property() {
        assert!(detect_harmonyos(&props(&[("hw_sc.build.platform.version", "4.3.0")])));
        assert!(detect_harmonyos(&props(&[("hw_sc.build.platform.version", "4.3.0"), ("hw_sc.build.os.enable", "true")])));
        // Not set, or empty: an ordinary Android.
        assert!(!detect_harmonyos(&props(&[("ro.product.manufacturer", "HUAWEI")])));
        assert!(!detect_harmonyos(&props(&[("hw_sc.build.platform.version", "  ")])));
        // EMUI-style: the platform property but the OS switch says no.
        assert!(!detect_harmonyos(&props(&[("hw_sc.build.platform.version", "11.0.0"), ("hw_sc.build.os.enable", "false")])));
    }

    #[test]
    fn support_comes_from_the_os_and_the_api_level() {
        assert!(matches!(wireless_support(true, Some(31)), WirelessSupport::Unsupported(r) if r.contains("HarmonyOS")));
        assert!(matches!(wireless_support(false, Some(29)), WirelessSupport::Unsupported(r) if r.contains("Android 11")));
        assert_eq!(wireless_support(false, Some(30)), WirelessSupport::Supported);
        assert_eq!(wireless_support(false, Some(36)), WirelessSupport::Supported);
        assert_eq!(wireless_support(false, None), WirelessSupport::Unknown);
    }

    #[test]
    fn the_probe_output_tells_off_from_unsupported() {
        // The HUAWEI tablet: the setting reads 0, and it is HarmonyOS: unsupported, not off.
        assert!(matches!(classify_wireless_probe("4.3.0|true|31|0\n"), WirelessDebugging::Unsupported(_)));
        // A normal phone, switched on and off.
        assert_eq!(classify_wireless_probe("||36|1\n"), WirelessDebugging::Enabled);
        assert_eq!(classify_wireless_probe("||36|0"), WirelessDebugging::Disabled);
        // Android 10: no such feature whatever the setting says.
        assert!(matches!(classify_wireless_probe("||29|null"), WirelessDebugging::Unsupported(_)));
        assert!(matches!(classify_wireless_probe("||36|null"), WirelessDebugging::Unknown(_)));
        assert!(matches!(classify_wireless_probe("garbage"), WirelessDebugging::Unknown(_)));
    }

    #[test]
    fn the_coloros_refusal_from_the_real_phone() {
        // Text captured on the OnePlus (ColorOS 16) on 2026-11-13, per the device session notes.
        let t = "Exception occurred while executing 'grant':\njava.lang.SecurityException: Neither user 2000 nor current process has android.permission.GRANT_RUNTIME_PERMISSIONS.\n\tat android.app.ContextImpl.enforce(ContextImpl.java:2236)";
        match classify_grant_output(false, t) {
            GrantOutcome::NeedsDeveloperOption { message } => {
                assert!(message.contains("Disable permission monitoring"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn other_outcomes() {
        assert_eq!(classify_grant_output(true, ""), GrantOutcome::Granted);
        assert!(matches!(
            classify_grant_output(false, "java.lang.SecurityException: Permission denial, must have one of: [android.permission.WRITE_SECURE_SETTINGS]"),
            GrantOutcome::NeedsDeveloperOption { .. }
        ));
        assert!(matches!(
            classify_grant_output(false, "Exception occurred while executing 'grant':\njava.lang.IllegalArgumentException: Unknown package: dev.axihub"),
            GrantOutcome::AppNotInstalled { .. }
        ));
        assert!(matches!(
            classify_grant_output(false, "java.lang.SecurityException: Package dev.axihub has not requested permission android.permission.WRITE_SECURE_SETTINGS"),
            GrantOutcome::PermissionNotDeclared { .. }
        ));
        assert!(matches!(classify_grant_output(false, "something odd"), GrantOutcome::Failed { .. }));
    }
}
