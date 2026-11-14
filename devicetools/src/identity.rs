//! Matching an adb device to its AxiHub identity.
//!
//! The AxiHub Android app writes `/sdcard/Android/data/dev.axihub/files/axihub-device.json`:
//! `{"device_id": "<64 hex>", "name": "...", "app_version": "..."}`. We read it over adb. When
//! the file cannot be read (older app, not written yet), a caller who knows each AxiHub
//! device's addresses can have devices matched by IP address instead.

use crate::adb::Adb;
use crate::devices::DeviceInfo;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

pub const APP_PACKAGE: &str = "dev.axihub";
pub const IDENTITY_PATH: &str = "/sdcard/Android/data/dev.axihub/files/axihub-device.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentitySource {
    /// Read from the app's identity file.
    File,
    /// Matched by one of the device's IP addresses.
    IpAddress,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxihubIdentity {
    /// 64 lower-case hex characters.
    pub device_id: String,
    pub name: Option<String>,
    pub app_version: Option<String>,
    pub source: IdentitySource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "detail", rename_all = "snake_case")]
pub enum IdentityStatus {
    NotChecked,
    /// Identity read from the file.
    Found,
    /// No file, but one of the device's addresses matched a known AxiHub device.
    MatchedByIp,
    /// The AxiHub app is not installed on the device.
    AppNotInstalled,
    /// The app is installed but has not written the identity file (an older version, or it
    /// has not run yet).
    FileMissing,
    /// The file exists but could not be read.
    Unreadable(String),
    /// The file was read but is not valid.
    Invalid(String),
    /// No file, and no known device has one of this device's addresses (or several do).
    NoMatch,
}

/// An AxiHub device the caller already knows, with the addresses it has been seen on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevice {
    pub device_id: String,
    pub name: Option<String>,
    /// IP addresses as text, v4 or v6.
    pub addresses: Vec<String>,
}

/// Parse the identity file. Strict about the device ID (64 hex characters).
pub fn parse_identity_json(text: &str) -> std::result::Result<AxihubIdentity, String> {
    #[derive(Deserialize)]
    struct File {
        device_id: String,
        name: Option<String>,
        app_version: Option<String>,
    }
    let f: File = serde_json::from_str(text.trim().trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let id = f.device_id.trim().to_ascii_lowercase();
    if id.len() != 64 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("device_id is not 64 hex characters ({} characters)", id.len()));
    }
    Ok(AxihubIdentity { device_id: id, name: f.name, app_version: f.app_version, source: IdentitySource::File })
}

/// The known device that owns one of `addresses`, if exactly one does.
pub fn match_by_ip<'a>(addresses: &[String], known: &'a [KnownDevice]) -> Option<&'a KnownDevice> {
    let mut hit: Option<&KnownDevice> = None;
    for k in known {
        if k.addresses.iter().any(|a| addresses.contains(a)) {
            if hit.is_some_and(|h| h.device_id != k.device_id) {
                return None; // ambiguous
            }
            hit = Some(k);
        }
    }
    hit
}

/// Status and, when found, the identity.
pub type IdentityLookupResult = (IdentityStatus, Option<AxihubIdentity>);
pub type IdentityLookup = Result<IdentityLookupResult>;

impl Adb {
    /// Read the identity file from one device.
    pub async fn read_identity(&self, serial: &str) -> IdentityLookup {
        let o = self.shell_default(serial, &format!("cat {IDENTITY_PATH}")).await?;
        if o.success {
            return Ok(match parse_identity_json(&o.stdout) {
                Ok(id) => (IdentityStatus::Found, Some(id)),
                Err(e) => (IdentityStatus::Invalid(e), None),
            });
        }
        let msg = format!("{}{}", o.stdout, o.stderr);
        let low = msg.to_lowercase();
        if low.contains("permission denied") || low.contains("not permitted") {
            return Ok((IdentityStatus::Unreadable(msg.trim().to_string()), None));
        }
        // Not there: tell "app not installed" from "app has not written it".
        let pm = self.shell_default(serial, &format!("pm path {APP_PACKAGE}")).await?;
        if pm.stdout.contains("package:") {
            Ok((IdentityStatus::FileMissing, None))
        } else {
            Ok((IdentityStatus::AppNotInstalled, None))
        }
    }

    /// Fill in `axihub` and `identity_status` for each online device: from the identity file
    /// where it exists, otherwise by matching the device's addresses against `known`.
    pub async fn resolve_identities(&self, devices: &mut [DeviceInfo], known: &[KnownDevice]) {
        let mut set: JoinSet<(usize, IdentityLookup)> = JoinSet::new();
        for (i, d) in devices.iter().enumerate() {
            if d.is_online() {
                let (adb, serial) = (self.clone(), d.serial.clone());
                set.spawn(async move { (i, adb.read_identity(&serial).await) });
            }
        }
        while let Some(Ok((i, r))) = set.join_next().await {
            let d = &mut devices[i];
            match r {
                Ok((status, id)) => {
                    d.axihub = id;
                    d.identity_status = status;
                }
                Err(e) => {
                    d.axihub = None;
                    d.identity_status = IdentityStatus::Unreadable(e.to_string());
                }
            }
        }
        for d in devices.iter_mut().filter(|d| d.is_online() && d.axihub.is_none()) {
            if let Some(k) = match_by_ip(&d.addresses, known) {
                d.axihub = Some(AxihubIdentity {
                    device_id: k.device_id.to_ascii_lowercase(),
                    name: k.name.clone(),
                    app_version: None,
                    source: IdentitySource::IpAddress,
                });
                d.identity_status = IdentityStatus::MatchedByIp;
            } else if !known.is_empty() && matches!(d.identity_status, IdentityStatus::FileMissing | IdentityStatus::AppNotInstalled) {
                // Keep the more useful reason (the app is missing / has no file) as is.
            } else if !known.is_empty() && d.identity_status == IdentityStatus::NotChecked {
                d.identity_status = IdentityStatus::NoMatch;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn parses_the_documented_file() {
        let j = format!(r#"{{"device_id": "{ID}", "name": "Pixel phone", "app_version": "0.2.1"}}"#);
        let id = parse_identity_json(&j).unwrap();
        assert_eq!(id.device_id, ID);
        assert_eq!(id.name.as_deref(), Some("Pixel phone"));
        assert_eq!(id.app_version.as_deref(), Some("0.2.1"));
        assert_eq!(id.source, IdentitySource::File);
    }

    #[test]
    fn tolerates_bom_case_and_missing_optionals() {
        let j = format!("\u{feff}{{\"device_id\":\"{}\"}}\n", ID.to_uppercase());
        let id = parse_identity_json(&j).unwrap();
        assert_eq!(id.device_id, ID);
        assert!(id.name.is_none());
    }

    #[test]
    fn rejects_bad_files() {
        assert!(parse_identity_json("not json").is_err());
        assert!(parse_identity_json(r#"{"device_id":"abc"}"#).is_err());
        assert!(parse_identity_json(&format!(r#"{{"device_id":"{}zz"}}"#, &ID[..62])).is_err());
        assert!(parse_identity_json(r#"{"name":"x"}"#).is_err());
    }

    fn k(id: &str, addrs: &[&str]) -> KnownDevice {
        KnownDevice { device_id: id.into(), name: None, addresses: addrs.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn ip_matching() {
        let known = vec![k("aa", &["10.0.0.27", "fe80::1"]), k("bb", &["10.0.0.85"])];
        let dev = vec!["100.64.0.19".to_string(), "10.0.0.27".to_string()];
        assert_eq!(match_by_ip(&dev, &known).unwrap().device_id, "aa");
        assert!(match_by_ip(&["10.0.0.1".to_string()], &known).is_none());
        // Two different AxiHub devices claiming the same address: refuse to guess.
        let clash = vec![k("aa", &["10.0.0.27"]), k("bb", &["10.0.0.27"])];
        assert!(match_by_ip(&dev, &clash).is_none());
    }
}
