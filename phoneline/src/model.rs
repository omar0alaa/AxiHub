//! The data every backend reports: phones and their state, calls on their lines, the
//! environment, and events. Everything here is `Serialize` + `Deserialize` with snake_case
//! names, so it can go to the web view and across the helper-process boundary as it is.

use serde::{Deserialize, Serialize};

/// Where a phone stands, from AxiHub's point of view. The states are ordered roughly by how
/// far setup has got; `Error` means the state could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneState {
    /// This system cannot carry calls (no phone-line API, or no implementation yet).
    Unsupported,
    /// The process has no package identity, so Windows will not let it use the phone line.
    NoIdentity,
    /// Windows refused access: another app holds the phone, or the privacy setting is off.
    AccessDenied,
    /// AxiHub is not registered to take this phone's calls.
    NotRegistered,
    /// Registered; the hands-free link is not connected.
    Registered,
    Connecting,
    /// Registered and connected: calls on this phone can be carried by the computer.
    Connected,
    Error,
}

/// The result of asking Windows for access to a phone (`DeviceAccessStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessStatus {
    Allowed,
    DeniedByUser,
    DeniedBySystem,
    Unspecified,
}

/// Whether the phone lets the computer take call audio (`TransportDeviceAudioRoutingStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioRoutingStatus {
    Unknown,
    CanRouteToPc,
    CannotRouteToPc,
}

/// The phone line a connected phone exposes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineInfo {
    pub id: String,
    pub name: String,
    pub can_dial: bool,
    /// The carrier, when the phone reports it over hands-free (often it does not while idle).
    pub network_name: Option<String>,
}

/// A phone that can carry calls (a paired phone offering Bluetooth hands-free), with its state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneStatus {
    /// Stable for as long as the phone stays paired. Opaque: pass it back as it is.
    pub id: String,
    pub name: String,
    /// Bluetooth address as `AA:BB:CC:00:11:22`, when known.
    pub address: Option<String>,
    pub state: PhoneState,
    /// One sentence for the user about `state`.
    pub detail: String,
    pub registered: Option<bool>,
    pub connected: Option<bool>,
    /// The last answer to an access request in this session; `None` before the first request.
    pub access: Option<AccessStatus>,
    pub audio_routing: Option<AudioRoutingStatus>,
    /// Whether the phone plays its ring tone over the hands-free link.
    pub in_band_ringing: Option<bool>,
    pub line: Option<LineInfo>,
    /// The last operation that failed on this phone, in words.
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallStatus {
    Incoming,
    Dialing,
    Talking,
    Held,
    Ended,
    Lost,
}

impl CallStatus {
    /// Still in progress (not ended or lost).
    pub fn is_live(self) -> bool {
        !matches!(self, CallStatus::Ended | CallStatus::Lost)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallDirection {
    Incoming,
    Outgoing,
    Unknown,
}

/// Where to send a call's audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioTarget {
    /// This computer's microphone and speakers (the hands-free device).
    Pc,
    /// The phone's own earpiece or headset.
    Phone,
}

impl std::str::FromStr for AudioTarget {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pc" | "computer" | "local" => Ok(AudioTarget::Pc),
            "phone" | "remote" => Ok(AudioTarget::Phone),
            other => Err(format!("unknown audio target {other:?}: use pc or phone")),
        }
    }
}

/// Where a call's audio is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioRoute {
    Pc,
    Phone,
    Unknown,
}

impl From<AudioTarget> for AudioRoute {
    fn from(t: AudioTarget) -> Self {
        match t {
            AudioTarget::Pc => AudioRoute::Pc,
            AudioTarget::Phone => AudioRoute::Phone,
        }
    }
}

/// A call on a phone's line, as the hands-free link sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCall {
    /// Stable for the life of the call on this computer.
    pub id: String,
    pub phone_id: String,
    pub status: CallStatus,
    pub direction: CallDirection,
    /// `None` when hidden or unknown.
    pub number: Option<String>,
    pub name: Option<String>,
    pub audio: AudioRoute,
    pub muted: bool,
    pub hold_supported: Option<bool>,
    /// Unix time in milliseconds.
    pub started_at: Option<i64>,
}

/// What a backend can do in the current environment, so a UI can hide what will not work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub register: bool,
    pub connect: bool,
    /// Dropping the hands-free link without unregistering. Windows has no call for this.
    pub disconnect: bool,
    /// Reporting the line's calls and their state.
    pub calls: bool,
    pub answer: bool,
    pub hang_up: bool,
    pub dial: bool,
    pub route_audio: bool,
    pub mute: bool,
}

impl Capabilities {
    pub fn none() -> Self {
        Capabilities::default()
    }
    /// Everything the Windows phone-line API offers (no disconnect).
    pub fn windows() -> Self {
        Capabilities {
            register: true,
            connect: true,
            disconnect: false,
            calls: true,
            answer: true,
            hang_up: true,
            dial: true,
            route_audio: true,
            mute: true,
        }
    }
}

/// The package identity the process runs with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageIdentity {
    pub full_name: String,
    pub family_name: Option<String>,
    /// The application user model ID.
    pub app_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendKind {
    /// Windows, in this process.
    Windows,
    /// The scripted fake.
    Fake,
    /// A helper process (which itself runs one of the others).
    Helper,
    /// A platform with no implementation yet.
    Unsupported,
}

/// What the backend found about the system it runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub backend: BackendKind,
    /// `windows`, `linux`, `macos`, or `fake`.
    pub platform: String,
    /// For example `10.0.26200.9974 (25H2)`.
    pub os_version: Option<String>,
    pub os_build: Option<u32>,
    /// The highest `Windows.ApplicationModel.Calls.CallsPhoneContract` major version present.
    pub calls_contract: Option<u16>,
    pub identity: Option<PackageIdentity>,
    pub developer_mode: Option<bool>,
    /// Settings > Privacy & security > Phone calls, as stored (`Allow` or `Deny`).
    pub phone_calls_consent: Option<String>,
    pub capabilities: Capabilities,
    /// Why calls cannot work here, in words; `None` when nothing stands in the way.
    pub problem: Option<String>,
}

/// Something changed. Snapshots, not deltas: each event carries the whole new state of what
/// it is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum PhoneLineEvent {
    PhoneAdded { phone: PhoneStatus },
    PhoneChanged { phone: PhoneStatus },
    PhoneRemoved { phone_id: String },
    /// The calls on one phone's line. Includes a call in `ended` once, just before it disappears;
    /// an empty list means no calls.
    CallsChanged { phone_id: String, calls: Vec<LineCall> },
    /// The helper process ended; nothing more will arrive from this backend.
    BackendLost { message: String },
}

/// Format a Bluetooth address as `AA:BB:CC:00:11:22`. Accepts 12 hex digits with or without
/// separators (`:`, `-`, `.`), in either case, as Windows reports them in different places.
pub fn format_bt_address(raw: &str) -> Option<String> {
    let hex: String = raw.chars().filter(|c| !matches!(c, ':' | '-' | '.' | ' ')).collect();
    if hex.len() != 12 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let up = hex.to_ascii_uppercase();
    Some(up.as_bytes().chunks(2).map(|p| std::str::from_utf8(p).unwrap_or("??")).collect::<Vec<_>>().join(":"))
}

/// Format a Bluetooth address held as a 48-bit number.
pub fn format_bt_address_u64(v: u64) -> Option<String> {
    if v == 0 || v >> 48 != 0 {
        return None;
    }
    format_bt_address(&format!("{v:012X}"))
}

/// Check and tidy a number to dial. Keeps digits, a leading `+`, `*`, `#` and `,` (pause);
/// drops spaces, dashes, dots and brackets.
pub fn normalize_number(input: &str) -> std::result::Result<String, String> {
    let mut out = String::new();
    for (i, c) in input.trim().chars().enumerate() {
        match c {
            '0'..='9' | '*' | '#' | ',' => out.push(c),
            '+' if i == 0 => out.push(c),
            ' ' | '-' | '.' | '(' | ')' => {}
            _ => return Err(format!("{input:?} is not a phone number: it contains {c:?}.")),
        }
    }
    if !out.chars().any(|c| c.is_ascii_digit() || c == '*' || c == '#') {
        return Err("Enter a phone number to dial.".to_string());
    }
    if out.len() > 40 {
        return Err("That number is too long to dial.".to_string());
    }
    Ok(out)
}

/// Find a phone by what a person might type: its index in the list, its id, its Bluetooth
/// address, or part of its name (case-insensitive). With no query, the first phone.
pub fn find_phone<'a>(phones: &'a [PhoneStatus], query: Option<&str>) -> std::result::Result<&'a PhoneStatus, String> {
    if phones.is_empty() {
        return Err(NO_PHONES.to_string());
    }
    let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) else {
        return Ok(&phones[0]);
    };
    if let Ok(i) = q.parse::<usize>() {
        return phones.get(i).ok_or_else(|| format!("There is no phone number {i} in the list (0 to {}).", phones.len() - 1));
    }
    let low = q.to_lowercase();
    if let Some(p) = phones.iter().find(|p| p.id.to_lowercase() == low) {
        return Ok(p);
    }
    if let Some(addr) = format_bt_address(q)
        && let Some(p) = phones.iter().find(|p| p.address.as_deref() == Some(addr.as_str()))
    {
        return Ok(p);
    }
    let hits: Vec<&PhoneStatus> = phones.iter().filter(|p| p.name.to_lowercase().contains(&low)).collect();
    match hits.len() {
        1 => Ok(hits[0]),
        0 => Err(format!("No phone matches {q:?}.")),
        n => Err(format!("{n} phones match {q:?}; use the index, the address or the id instead.")),
    }
}

/// Said when no phone can carry calls.
pub const NO_PHONES: &str = "No phone that can carry calls was found. Pair the phone in Settings > Bluetooth & devices, and on the phone allow \"Calls\" (phone audio) for this computer in its Bluetooth settings.";

/// The usual sentence for a state. Backends pass their own text for `Unsupported` and `Error`.
pub fn state_detail(state: PhoneState, access: Option<AccessStatus>, other: Option<&str>) -> String {
    match state {
        PhoneState::Unsupported => other.unwrap_or("This system cannot carry phone calls.").to_string(),
        PhoneState::NoIdentity => "AxiHub's calls helper is running without its Windows package identity, so it cannot take calls. Set up the calls package first.".to_string(),
        PhoneState::AccessDenied => match access {
            Some(AccessStatus::DeniedByUser) => DENIED_BY_USER.to_string(),
            _ => DENIED_BY_SYSTEM.to_string(),
        },
        PhoneState::NotRegistered => "AxiHub is not set up to take this phone's calls yet.".to_string(),
        PhoneState::Registered => "AxiHub takes this phone's calls; the hands-free link is not connected.".to_string(),
        PhoneState::Connecting => "Connecting the hands-free link...".to_string(),
        PhoneState::Connected => "Connected: this phone's calls can be answered and heard on this computer.".to_string(),
        PhoneState::Error => other.unwrap_or("The phone's state could not be read.").to_string(),
    }
}

pub const DENIED_BY_SYSTEM: &str = "Windows refused access to this phone. Usually another app (such as Phone Link) is taking this phone's calls, or Settings > Privacy & security > Phone calls is off. Turn calls off in the other app, or remove the phone in Bluetooth settings and pair it again.";
pub const DENIED_BY_USER: &str = "Phone-call access for AxiHub is turned off in Settings > Privacy & security > Phone calls.";

/// Windows file time (100 ns ticks since 1601) to Unix milliseconds.
pub fn filetime_to_unix_ms(ticks: i64) -> Option<i64> {
    const EPOCH_DIFF: i64 = 116_444_736_000_000_000;
    if ticks <= EPOCH_DIFF {
        return None;
    }
    Some((ticks - EPOCH_DIFF) / 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(id: &str, name: &str, addr: &str) -> PhoneStatus {
        PhoneStatus {
            id: id.into(),
            name: name.into(),
            address: Some(addr.into()),
            state: PhoneState::NotRegistered,
            detail: String::new(),
            registered: Some(false),
            connected: Some(false),
            access: None,
            audio_routing: None,
            in_band_ringing: None,
            line: None,
            last_error: None,
        }
    }

    #[test]
    fn formats_addresses() {
        assert_eq!(format_bt_address("aabbcc001122").as_deref(), Some("AA:BB:CC:00:11:22"));
        assert_eq!(format_bt_address("AA:BB:CC:00:11:22").as_deref(), Some("AA:BB:CC:00:11:22"));
        assert_eq!(format_bt_address("aa-bb-cc-00-11-22").as_deref(), Some("AA:BB:CC:00:11:22"));
        assert_eq!(format_bt_address("AABBCC00112"), None);
        assert_eq!(format_bt_address("AABBCC00112G"), None);
        assert_eq!(format_bt_address_u64(0xAABB_CC00_1122).as_deref(), Some("AA:BB:CC:00:11:22"));
        assert_eq!(format_bt_address_u64(0), None);
        assert_eq!(format_bt_address_u64(1 << 50), None);
    }

    #[test]
    fn normalises_numbers() {
        assert_eq!(normalize_number(" +1 (555) 010-0").unwrap(), "+15550100");
        assert_eq!(normalize_number("*#06#").unwrap(), "*#06#");
        assert_eq!(normalize_number("5550100,,1").unwrap(), "5550100,,1");
        assert!(normalize_number("").is_err());
        assert!(normalize_number("+").is_err());
        assert!(normalize_number("1+2").is_err());
        assert!(normalize_number("call me").is_err());
        assert!(normalize_number(&"1".repeat(41)).is_err());
    }

    #[test]
    fn finds_phones_the_way_people_type_them() {
        let list = vec![phone("fake:pixel", "Pixel phone", "AA:BB:CC:00:11:22"), phone("fake:work", "Work phone", "AA:BB:CC:00:11:33")];
        assert_eq!(find_phone(&list, None).unwrap().id, "fake:pixel");
        assert_eq!(find_phone(&list, Some("1")).unwrap().id, "fake:work");
        assert_eq!(find_phone(&list, Some("FAKE:WORK")).unwrap().id, "fake:work");
        assert_eq!(find_phone(&list, Some("aabbcc001133")).unwrap().id, "fake:work");
        assert_eq!(find_phone(&list, Some("pixel")).unwrap().id, "fake:pixel");
        assert!(find_phone(&list, Some("phone")).unwrap_err().contains("2 phones match"));
        assert!(find_phone(&list, Some("7")).is_err());
        assert!(find_phone(&list, Some("tablet")).is_err());
        assert_eq!(find_phone(&[], None).unwrap_err(), NO_PHONES);
    }

    #[test]
    fn audio_targets_parse() {
        assert_eq!("PC".parse::<AudioTarget>().unwrap(), AudioTarget::Pc);
        assert_eq!("phone".parse::<AudioTarget>().unwrap(), AudioTarget::Phone);
        assert!("speaker".parse::<AudioTarget>().is_err());
    }

    #[test]
    fn file_times() {
        assert_eq!(filetime_to_unix_ms(116_444_736_000_000_000 + 10_000), Some(1));
        assert_eq!(filetime_to_unix_ms(0), None);
    }

    #[test]
    fn events_serialise_with_a_tag() {
        let e = PhoneLineEvent::PhoneRemoved { phone_id: "x".into() };
        assert_eq!(serde_json::to_string(&e).unwrap(), r#"{"event":"phone_removed","phone_id":"x"}"#);
        let s = serde_json::to_string(&PhoneState::NotRegistered).unwrap();
        assert_eq!(s, "\"not_registered\"");
    }
}
