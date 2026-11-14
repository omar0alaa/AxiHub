//! `settings.json`: the user's settings plus what the core remembers between runs.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::types::{Settings, SettingsPatch};

pub const MAX_NAME_BYTES: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SettingsFile {
    device_name: String,
    #[serde(default)]
    start_at_login: bool,
    #[serde(default)]
    local_network_only: bool,
    /// The UDP port of the last run, reused so paired devices' cached addresses stay valid.
    #[serde(default)]
    last_port: u16,
}

pub(crate) struct SettingsStore {
    path: PathBuf,
    file: SettingsFile,
}

impl SettingsStore {
    /// Loads `settings.json`, creating it with `default_name` on first run.
    pub fn load(dir: &Path, default_name: &str) -> Result<Self> {
        let path = dir.join("settings.json");
        let file = match super::read_json::<SettingsFile>(&path)? {
            Some(f) => f,
            None => {
                let f = SettingsFile {
                    device_name: default_name.to_string(),
                    start_at_login: false,
                    local_network_only: false,
                    last_port: 0,
                };
                super::write_json(&path, &f)?;
                f
            }
        };
        Ok(SettingsStore { path, file })
    }

    pub fn get(&self) -> Settings {
        Settings {
            device_name: self.file.device_name.clone(),
            start_at_login: self.file.start_at_login,
            local_network_only: self.file.local_network_only,
        }
    }

    pub fn last_port(&self) -> u16 {
        self.file.last_port
    }

    pub fn set_last_port(&mut self, port: u16) -> Result<()> {
        if self.file.last_port != port {
            self.file.last_port = port;
            super::write_json(&self.path, &self.file)?;
        }
        Ok(())
    }

    /// Applies a patch and saves. The name must already be validated (`validate_name`).
    pub fn apply(&mut self, patch: &SettingsPatch) -> Result<Settings> {
        if let Some(n) = &patch.device_name {
            self.file.device_name = n.clone();
        }
        if let Some(v) = patch.start_at_login {
            self.file.start_at_login = v;
        }
        if let Some(v) = patch.local_network_only {
            self.file.local_network_only = v;
        }
        super::write_json(&self.path, &self.file)?;
        Ok(self.get())
    }
}

/// Trims the name and checks it is usable: not empty, no control characters, at most
/// `MAX_NAME_BYTES` bytes of UTF-8 (the mDNS advertisement has room for about 230).
pub fn validate_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("the device name must not be empty".into());
    }
    if n.chars().any(char::is_control) {
        return Err("the device name must not contain control characters".into());
    }
    if n.len() > MAX_NAME_BYTES {
        return Err(format!("the device name must be at most {MAX_NAME_BYTES} bytes"));
    }
    Ok(n.to_string())
}

/// The host's name, for the first-run device name: asked of the operating system (Windows:
/// the DNS host name, which keeps the case the user typed; elsewhere `gethostname`), then the
/// `COMPUTERNAME`/`HOSTNAME` variables and `/etc/hostname`. "localhost" (Android's usual
/// answer) does not count. Empty if nothing usable was found; the caller has the last word.
pub fn host_name() -> String {
    let usable = |s: &str| {
        let s = s.trim();
        !s.is_empty() && !s.eq_ignore_ascii_case("localhost") && !s.starts_with("localhost.")
    };
    if let Some(n) = os_host_name()
        && usable(&n)
    {
        return n.trim().to_string();
    }
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(var)
            && usable(&v)
        {
            return v.trim().to_string();
        }
    }
    if let Ok(v) = std::fs::read_to_string("/etc/hostname")
        && usable(&v)
    {
        return v.trim().to_string();
    }
    String::new()
}

#[cfg(windows)]
fn os_host_name() -> Option<String> {
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNameDnsHostname, ComputerNameNetBIOS, GetComputerNameExW,
    };
    for kind in [ComputerNameDnsHostname, ComputerNameNetBIOS] {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is writable for `len` UTF-16 units; on success `len` holds the
        // number of units written (without the terminating zero).
        if unsafe { GetComputerNameExW(kind, buf.as_mut_ptr(), &mut len) } != 0 {
            let name = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
            if !name.trim().is_empty() {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(unix)]
fn os_host_name() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is writable for its full length; gethostname writes at most that many
    // bytes and the result is cut at the first zero below.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..end]).into_owned())
}

#[cfg(not(any(windows, unix)))]
fn os_host_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_persist() {
        let dir = crate::storage::test_dir("settings");
        let mut s = SettingsStore::load(&dir, "First").unwrap();
        assert_eq!(s.get().device_name, "First");
        s.apply(&SettingsPatch { local_network_only: Some(true), ..Default::default() }).unwrap();
        s.set_last_port(47800).unwrap();
        let s2 = SettingsStore::load(&dir, "ignored").unwrap();
        assert_eq!(s2.get(), Settings { device_name: "First".into(), start_at_login: false, local_network_only: true });
        assert_eq!(s2.last_port(), 47800);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn host_name_comes_from_the_system() {
        let n = host_name();
        println!("host name: {n:?}");
        assert!(validate_name(&n).is_ok(), "this machine has a usable host name");
        assert!(!n.eq_ignore_ascii_case("localhost"));
        // On Windows the system's answer does not depend on the environment.
        #[cfg(windows)]
        assert!(os_host_name().is_some_and(|s| !s.trim().is_empty()));
    }

    #[test]
    fn names_are_validated() {
        assert_eq!(validate_name("  حاسوب عمر ").unwrap(), "حاسوب عمر");
        assert!(validate_name("   ").is_err());
        assert!(validate_name("a\nb").is_err());
        assert!(validate_name(&"x".repeat(MAX_NAME_BYTES + 1)).is_err());
    }
}
