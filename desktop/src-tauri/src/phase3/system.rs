//! This computer, for phase 3's small additions:
//!
//! - [`model`]: the maker and model the hello carries (`HubConfig.model`), read from the firmware's
//!   own description (Windows: the registry's copy of the SMBIOS strings; Linux: `/sys/class/dmi/id`).
//!   Placeholder strings that boards ship with ("To Be Filled By O.E.M.", "System Product Name")
//!   count as unknown. Nothing here needs a permission or shows a prompt.
//! - [`firewall_rule`]: the rule that lets other devices find this PC when Windows Firewall blocks
//!   discovery. It is shown to the user to copy; AxiHub never runs it.
//! - [`CloseAction`]: what closing the main window does (keep running in the tray, or quit), kept
//!   in the shell's own `shell.json` (next to `screen.json`; `<AXIHUB_DATA_DIR>\shell` for a test copy).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

// ---------------------------------------------------------------- model

/// Board vendors' placeholders, compared without case.
const PLACEHOLDERS: [&str; 10] = [
    "to be filled by o.e.m.",
    "system product name",
    "system manufacturer",
    "default string",
    "not applicable",
    "not specified",
    "none",
    "o.e.m.",
    "oem",
    "unknown",
];

fn real(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && !PLACEHOLDERS.contains(&t.to_lowercase().as_str())).then(|| t.to_string())
}

/// "Maker Model" from the two firmware strings, without repeating the maker when the model already
/// starts with it ("LENOVO" + "ThinkPad X1" vs "Dell Inc." + "Dell XPS 13"). Empty when unknown.
pub fn model_from(maker: &str, product: &str) -> String {
    let maker = real(maker).map(|m| tidy_maker(&m));
    let product = real(product);
    match (maker, product) {
        (Some(m), Some(p)) if p.to_lowercase().starts_with(&m.to_lowercase()) => p,
        (Some(m), Some(p)) => format!("{m} {p}"),
        (None, Some(p)) => p,
        // A maker alone says too little to be a model.
        _ => String::new(),
    }
    .chars()
    .take(128)
    .collect()
}

/// "Dell Inc." -> "Dell", "LENOVO" -> "Lenovo", "ASUSTeK COMPUTER INC." -> "ASUS".
fn tidy_maker(m: &str) -> String {
    let lower = m.to_lowercase();
    if lower.starts_with("asustek") {
        return "ASUS".into();
    }
    if lower.starts_with("hewlett-packard") || lower == "hp" {
        return "HP".into();
    }
    if lower.starts_with("micro-star") {
        return "MSI".into();
    }
    let trimmed = m.trim_end_matches('.').trim_end_matches(" Inc").trim_end_matches(" Corporation").trim_end_matches(" Ltd").trim();
    if trimmed.chars().all(|c| !c.is_lowercase()) && trimmed.len() > 4 {
        let mut c = trimmed.chars();
        return c.next().map(|f| f.to_string() + &c.as_str().to_lowercase()).unwrap_or_default();
    }
    trimmed.to_string()
}

/// This computer's maker and model, or empty when the firmware does not say.
pub fn model() -> String {
    let (maker, product) = firmware_strings();
    model_from(&maker, &product)
}

#[cfg(windows)]
fn firmware_strings() -> (String, String) {
    use windows::{
        core::{HSTRING, PCWSTR},
        Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
    };
    let read = |name: &str| -> String {
        let key = HSTRING::from("HARDWARE\\DESCRIPTION\\System\\BIOS");
        let value = HSTRING::from(name);
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
        };
        if r.is_err() {
            return String::new();
        }
        let n = (len as usize / 2).min(buf.len());
        String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string()
    };
    (read("SystemManufacturer"), read("SystemProductName"))
}

#[cfg(not(windows))]
fn firmware_strings() -> (String, String) {
    let read = |f: &str| std::fs::read_to_string(format!("/sys/class/dmi/id/{f}")).unwrap_or_default();
    (read("sys_vendor"), read("product_name"))
}

// ---------------------------------------------------------------- firewall

/// The rule an administrator can add when Windows Firewall keeps other devices from finding this PC:
/// inbound traffic to this program (AxiHub's own connections and local discovery), on private
/// networks only. Shown to the user, never run by the app.
pub fn firewall_rule() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "AxiHub.exe".into());
    if cfg!(windows) {
        format!("New-NetFirewallRule -DisplayName \"AxiHub\" -Direction Inbound -Action Allow -Profile Private -Program \"{exe}\"")
    } else {
        // Linux (decision 10 of the design): a help line for the usual firewall front ends.
        "sudo firewall-cmd --permanent --add-service=mdns && sudo firewall-cmd --reload".into()
    }
}

// ---------------------------------------------------------------- closing the window

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseAction {
    /// Hide the window; AxiHub keeps running in the tray.
    Tray,
    /// Quit AxiHub.
    Quit,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellPrefs {
    /// `None` until the user has chosen (the first close asks).
    pub close_action: Option<CloseAction>,
    /// The phone line chosen for each paired phone's call sound (`axihub-phoneline` phone id).
    pub call_lines: std::collections::BTreeMap<String, String>,
    /// Paired phones whose call sound the user chose to keep on the phone ("Not now").
    pub call_sound_declined: Vec<String>,
}

fn prefs_path(app: &AppHandle) -> PathBuf {
    if let Ok(dir) = std::env::var("AXIHUB_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir.trim()).join("shell").join("shell.json");
        }
    }
    app.path().app_config_dir().unwrap_or_else(|_| std::env::temp_dir().join("dev.axihub.desktop")).join("shell.json")
}

pub fn load_prefs(app: &AppHandle) -> ShellPrefs {
    std::fs::read(prefs_path(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn update_prefs(app: &AppHandle, f: impl FnOnce(&mut ShellPrefs)) -> Result<ShellPrefs, String> {
    let mut p = load_prefs(app);
    f(&mut p);
    let path = prefs_path(app);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, serde_json::to_vec_pretty(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_read_like_a_product_name() {
        assert_eq!(model_from("LENOVO", "21KDCTO1WW"), "Lenovo 21KDCTO1WW");
        assert_eq!(model_from("Dell Inc.", "Dell XPS 13 9340"), "Dell XPS 13 9340");
        assert_eq!(model_from("Dell Inc.", "XPS 13 9340"), "Dell XPS 13 9340");
        assert_eq!(model_from("ASUSTeK COMPUTER INC.", "ROG Strix G16"), "ASUS ROG Strix G16");
        assert_eq!(model_from("Micro-Star International Co., Ltd.", "MS-7D75"), "MSI MS-7D75");
        assert_eq!(model_from("To Be Filled By O.E.M.", "To Be Filled By O.E.M."), "");
        assert_eq!(model_from("System manufacturer", "System Product Name"), "");
        assert_eq!(model_from("", "Surface Laptop 7"), "Surface Laptop 7");
        assert_eq!(model_from("Microsoft Corporation", ""), "");
    }

    #[test]
    fn the_firewall_rule_names_this_program_and_private_networks_only() {
        let rule = firewall_rule();
        if cfg!(windows) {
            assert!(rule.starts_with("New-NetFirewallRule"));
            assert!(rule.contains("-Profile Private"));
            assert!(rule.contains("-Program \""));
        }
    }

    #[test]
    fn prefs_read_back_with_defaults() {
        let p: ShellPrefs = serde_json::from_str(r#"{"close_action":"quit"}"#).unwrap();
        assert_eq!(p.close_action, Some(CloseAction::Quit));
        assert!(p.call_lines.is_empty());
        let none: ShellPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(none.close_action, None);
    }
}
