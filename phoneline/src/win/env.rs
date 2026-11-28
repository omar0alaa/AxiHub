//! What the Windows implementation finds about the system before it starts: package identity,
//! the OS build, which version of the calls API is present, Developer Mode and the phone-call
//! privacy setting. Everything here only reads.

use crate::model::*;
use windows::Foundation::Metadata::ApiInformation;
use windows::core::HSTRING;
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

const CALLS_CONTRACT: &str = "Windows.ApplicationModel.Calls.CallsPhoneContract";

fn reg_string(root: &windows_registry::Key, path: &str, name: &str) -> Option<String> {
    let k = root.open(path).ok()?;
    k.get_string(name).ok().or_else(|| k.get_u32(name).ok().map(|n| n.to_string()))
}

fn reg_u32(root: &windows_registry::Key, path: &str, name: &str) -> Option<u32> {
    root.open(path).ok()?.get_u32(name).ok()
}

/// The highest CallsPhoneContract major version present, or `None` when not even v1 is.
fn calls_contract() -> Option<u16> {
    let name = HSTRING::from(CALLS_CONTRACT);
    let mut best = None;
    for major in 1u16..=12 {
        if ApiInformation::IsApiContractPresentByMajor(&name, major).unwrap_or(false) {
            best = Some(major);
        } else if best.is_some() {
            break;
        }
    }
    best
}

pub fn probe() -> Environment {
    let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = reg_string(LOCAL_MACHINE, cv, "CurrentBuild").and_then(|s| s.parse::<u32>().ok());
    let ubr = reg_u32(LOCAL_MACHINE, cv, "UBR");
    let display = reg_string(LOCAL_MACHINE, cv, "DisplayVersion");
    let os_version = build.map(|b| {
        let mut s = format!("10.0.{b}");
        if let Some(u) = ubr {
            s.push_str(&format!(".{u}"));
        }
        if let Some(d) = &display {
            s.push_str(&format!(" ({d})"));
        }
        s
    });

    let unlock = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock";
    let developer_mode = reg_u32(LOCAL_MACHINE, unlock, "AllowDevelopmentWithoutDevLicense").map(|v| v == 1).or(Some(false));
    let consent_path = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\phoneCall";
    let phone_calls_consent = reg_string(CURRENT_USER, consent_path, "Value").or_else(|| reg_string(LOCAL_MACHINE, consent_path, "Value"));

    let identity = crate::identity::current();
    let contract = calls_contract();
    let supported = contract.unwrap_or(0) >= super::MIN_CALLS_CONTRACT;
    let problem = if !supported {
        Some(format!(
            "This version of Windows ({}) does not have the phone-line API AxiHub needs (CallsPhoneContract {} or later; found {}). Calls through the computer need Windows 11.",
            os_version.as_deref().unwrap_or("unknown build"),
            super::MIN_CALLS_CONTRACT,
            contract.map(|c| c.to_string()).unwrap_or_else(|| "none".into())
        ))
    } else if identity.is_none() {
        Some(crate::error::NO_IDENTITY.to_string())
    } else if phone_calls_consent.as_deref() == Some("Deny") {
        Some(DENIED_BY_USER.to_string())
    } else {
        None
    };
    Environment {
        backend: BackendKind::Windows,
        platform: "windows".into(),
        os_version,
        os_build: build,
        calls_contract: contract,
        capabilities: if supported && identity.is_some() { Capabilities::windows() } else { Capabilities::none() },
        identity,
        developer_mode,
        phone_calls_consent,
        problem,
    }
}
