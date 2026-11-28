//! `paired.json`: the trust list. A device is paired exactly when it is in this list.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::types::{Capability, DeviceType, PairingMethod, Platform};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedRecord {
    /// 64 lowercase hex characters.
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
    #[serde(default)]
    pub platform: Option<Platform>,
    /// Unix milliseconds.
    pub paired_at: u64,
    pub method: PairingMethod,
    /// What the device offered in its last hello.
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// Switched off by this device for that device.
    #[serde(default)]
    pub disabled_capabilities: Vec<String>,
    /// The device's model from its hello (0.6.0); `None` until a hello carried one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// What a hello tells us about a paired device.
#[derive(Debug, Clone, PartialEq)]
pub struct HelloInfo {
    pub name: String,
    pub device_type: DeviceType,
    pub platform: Option<Platform>,
    pub capabilities: Vec<Capability>,
    /// `None` when the hello carried none (cores before 0.6.0, or unknown): the stored one stays.
    pub model: Option<String>,
}

pub(crate) struct TrustStore {
    path: PathBuf,
    devices: Vec<PairedRecord>,
}

/// Spike S1/S2 `trusted.json` entry (paired_at in seconds).
#[derive(Deserialize)]
struct LegacyTrusted {
    id: String,
    name: String,
    device_type: String,
    method: String,
    paired_at: u64,
}

impl TrustStore {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("paired.json");
        let devices = match super::read_json::<Vec<PairedRecord>>(&path)? {
            Some(d) => d,
            None => {
                // One-time import from a spike data directory.
                let legacy = super::read_json::<Vec<LegacyTrusted>>(&dir.join("trusted.json"))?.unwrap_or_default();
                let d: Vec<PairedRecord> = legacy
                    .into_iter()
                    .filter(|l| is_device_id(&l.id))
                    .map(|l| PairedRecord {
                        id: l.id,
                        name: l.name,
                        device_type: DeviceType::parse_lenient(&l.device_type),
                        platform: None,
                        paired_at: l.paired_at.saturating_mul(1000),
                        method: if l.method == "token" { PairingMethod::Token } else { PairingMethod::Code },
                        capabilities: vec![],
                        disabled_capabilities: vec![],
                        model: None,
                    })
                    .collect();
                super::write_json(&path, &d)?;
                d
            }
        };
        Ok(TrustStore { path, devices })
    }

    pub fn all(&self) -> &[PairedRecord] {
        &self.devices
    }

    pub fn get(&self, id: &str) -> Option<&PairedRecord> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// Adds or re-pairs a device. A re-paired device keeps its disabled capabilities.
    pub fn add(&mut self, id: &str, name: &str, device_type: DeviceType, method: PairingMethod, now_ms: u64) -> Result<()> {
        let old = self.devices.iter().position(|d| d.id == id).map(|i| self.devices.remove(i));
        self.devices.push(PairedRecord {
            id: id.to_string(),
            name: name.to_string(),
            device_type,
            platform: old.as_ref().and_then(|o| o.platform),
            paired_at: now_ms,
            method,
            capabilities: old.as_ref().map(|o| o.capabilities.clone()).unwrap_or_default(),
            model: old.as_ref().and_then(|o| o.model.clone()),
            disabled_capabilities: old.map(|o| o.disabled_capabilities).unwrap_or_default(),
        });
        self.save()
    }

    /// Removes a device. Returns whether it was there.
    pub fn remove(&mut self, id: &str) -> Result<bool> {
        let before = self.devices.len();
        self.devices.retain(|d| d.id != id);
        if self.devices.len() == before {
            return Ok(false);
        }
        self.save()?;
        Ok(true)
    }

    /// Records what the device said in its hello. Returns whether anything changed.
    pub fn update_from_hello(&mut self, id: &str, hello: &HelloInfo) -> Result<bool> {
        let Some(d) = self.devices.iter_mut().find(|d| d.id == id) else { return Ok(false) };
        let changed = d.name != hello.name
            || d.device_type != hello.device_type
            || (hello.platform.is_some() && d.platform != hello.platform)
            || (hello.model.is_some() && d.model != hello.model)
            || d.capabilities != hello.capabilities;
        if !changed {
            return Ok(false);
        }
        if !hello.name.is_empty() {
            d.name = hello.name.clone();
        }
        d.device_type = hello.device_type;
        if hello.platform.is_some() {
            d.platform = hello.platform;
        }
        if hello.model.is_some() {
            d.model = hello.model.clone();
        }
        d.capabilities = hello.capabilities.clone();
        self.save()?;
        Ok(true)
    }

    /// Switches a capability on or off for a device. Returns whether anything changed;
    /// `None` if the device is not paired.
    pub fn set_capability_enabled(&mut self, id: &str, capability: &str, enabled: bool) -> Result<Option<bool>> {
        let Some(d) = self.devices.iter_mut().find(|d| d.id == id) else { return Ok(None) };
        let has = d.disabled_capabilities.iter().any(|c| c == capability);
        let changed = match (enabled, has) {
            (true, true) => {
                d.disabled_capabilities.retain(|c| c != capability);
                true
            }
            (false, false) => {
                d.disabled_capabilities.push(capability.to_string());
                d.disabled_capabilities.sort();
                true
            }
            _ => false,
        };
        if changed {
            self.save()?;
        }
        Ok(Some(changed))
    }

    /// The capability framework reads the disabled list directly (`caps::allowed`).
    #[cfg(test)]
    pub fn is_enabled(&self, id: &str, capability: &str) -> bool {
        self.get(id).is_some_and(|d| !d.disabled_capabilities.iter().any(|c| c == capability))
    }

    fn save(&self) -> Result<()> {
        super::write_json(&self.path, &self.devices)
    }
}

pub fn is_device_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CapabilityRole;

    const A: &str = "aa00000000000000000000000000000000000000000000000000000000000000";
    const B: &str = "bb00000000000000000000000000000000000000000000000000000000000000";

    #[test]
    fn trust_store_persists_and_updates() {
        let dir = crate::storage::test_dir("trust");
        let mut t = TrustStore::load(&dir).unwrap();
        assert!(t.all().is_empty());
        t.add(A, "Phone", DeviceType::Phone, PairingMethod::Code, 1000).unwrap();
        t.add(B, "Tablet", DeviceType::Tablet, PairingMethod::Token, 2000).unwrap();
        assert_eq!(t.set_capability_enabled(A, "status", false).unwrap(), Some(true));
        assert_eq!(t.set_capability_enabled(A, "status", false).unwrap(), Some(false));
        assert_eq!(t.set_capability_enabled("cc", "status", false).unwrap(), None);
        assert!(!t.is_enabled(A, "status"));
        assert!(t.is_enabled(B, "status"));

        let hello = HelloInfo {
            name: "Pixel phone".into(),
            device_type: DeviceType::Phone,
            platform: Some(Platform::Android),
            capabilities: vec![Capability { id: "status".into(), roles: vec![CapabilityRole::Source], version: 1 }],
            model: Some("Pixel phone model".into()),
        };
        assert!(t.update_from_hello(A, &hello).unwrap());
        assert!(!t.update_from_hello(A, &hello).unwrap());
        // A hello without a model (an older core) keeps the stored one.
        assert!(!t.update_from_hello(A, &HelloInfo { model: None, ..hello.clone() }).unwrap());
        assert_eq!(t.get(A).unwrap().model.as_deref(), Some("Pixel phone model"));

        // Re-pairing keeps the switches.
        t.add(A, "Phone again", DeviceType::Phone, PairingMethod::Token, 3000).unwrap();

        let t2 = TrustStore::load(&dir).unwrap();
        let a = t2.get(A).unwrap();
        assert_eq!(a.name, "Phone again");
        assert_eq!(a.platform, Some(Platform::Android));
        assert_eq!(a.model.as_deref(), Some("Pixel phone model"), "kept across re-pairing and restarts");
        assert_eq!(a.disabled_capabilities, vec!["status".to_string()]);
        assert_eq!(a.paired_at, 3000);
        assert_eq!(t2.all().len(), 2);

        let mut t3 = t2;
        assert!(t3.remove(B).unwrap());
        assert!(!t3.remove(B).unwrap());
        assert!(!TrustStore::load(&dir).unwrap().contains(B));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn imports_spike_trust_list() {
        let dir = crate::storage::test_dir("trust-legacy");
        let legacy = serde_json::json!([
            {"id": A, "name": "S1 desk", "device_type": "desktop", "method": "code", "paired_at": 1_794_000_000u64},
            {"id": "not-a-key", "name": "bad", "device_type": "?", "method": "code", "paired_at": 1}
        ]);
        std::fs::write(dir.join("trusted.json"), legacy.to_string()).unwrap();
        let t = TrustStore::load(&dir).unwrap();
        assert_eq!(t.all().len(), 1);
        assert_eq!(t.get(A).unwrap().paired_at, 1_794_000_000_000);
        assert!(dir.join("paired.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn device_ids() {
        assert!(is_device_id(A));
        assert!(!is_device_id(&A.to_uppercase()));
        assert!(!is_device_id("aa"));
    }
}
