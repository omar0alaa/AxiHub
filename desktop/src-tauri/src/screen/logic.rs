//! Pure decisions for the Screen feature, kept apart from processes and state so they can be tested:
//!
//! - **Addresses.** The core lists the IP addresses it knows for each paired device
//!   (`PairedDevice.addresses`); [`known_devices`] hands them to the library's IP fallback for
//!   recognising a device that has no AxiHub identity file.
//! - **Matching** an adb device to a paired AxiHub device ([`match_devices`]): the app's identity
//!   file first, then what this computer remembers (learned from an earlier match, or chosen by
//!   the user), then an IP address the core saw the device on.
//! - **Readiness** of one paired device for mirroring ([`readiness`]), with the route to suggest
//!   when it is not connected ([`suggested_route`]).

use std::collections::BTreeMap;

use axihub_devicetools::{ConnectionType, DeviceInfo, DeviceState, IdentitySource, KnownDevice};
use serde::{Deserialize, Serialize};

use super::prefs::{DeviceFacts, DevicePrefs};

// ---------------------------------------------------------------- addresses

/// `KnownDevice` entries for the library's IP fallback, one per paired device the core knows an
/// address for.
pub fn known_devices(paired: &[PairedRef]) -> Vec<KnownDevice> {
    paired
        .iter()
        .filter(|p| !p.addresses.is_empty())
        .map(|p| KnownDevice { device_id: p.id.clone(), name: Some(p.name.clone()), addresses: p.addresses.clone() })
        .collect()
}

// ---------------------------------------------------------------- matching

/// A paired device as far as matching needs it.
#[derive(Debug, Clone)]
pub struct PairedRef {
    pub id: String,
    pub name: String,
    /// The IP addresses the core knows for the device (`PairedDevice.addresses`, no ports).
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchSource {
    /// The AxiHub app's identity file on the device names this paired device.
    File,
    /// The user said which device it is.
    Manual,
    /// This computer matched it before (by the file or an address) and remembers its serial.
    Remembered,
    /// One of the device's addresses is one the core reached this paired device on.
    Ip,
}

impl MatchSource {
    fn rank(self) -> u8 {
        match self {
            MatchSource::File => 0,
            MatchSource::Manual => 1,
            MatchSource::Remembered => 2,
            MatchSource::Ip => 3,
        }
    }
}

/// Which adb device (by serial) is which paired device, and how that was decided.
pub type Matches = BTreeMap<String, (String, MatchSource)>;

fn serials_of(d: &DeviceInfo) -> impl Iterator<Item = &String> {
    std::iter::once(&d.serial).chain(d.alternate_serials.iter())
}

/// Matches adb devices to paired devices. One adb device per paired device: when two claim the
/// same one, the better source wins, then an online one, then USB.
pub fn match_devices(adb: &[DeviceInfo], paired: &[PairedRef], prefs: &BTreeMap<String, DevicePrefs>) -> Matches {
    let is_paired = |id: &str| paired.iter().any(|p| p.id == id);
    let mut candidates: Vec<(&DeviceInfo, String, MatchSource)> = Vec::new();
    for d in adb {
        let from_file = d.axihub.as_ref().filter(|a| a.source == IdentitySource::File).map(|a| a.device_id.clone()).filter(|id| is_paired(id));
        let remembered = paired.iter().find_map(|p| {
            let mem = prefs.get(&p.id)?;
            let hw = d.hardware_serial.as_ref().is_some_and(|hs| mem.hardware_serials.contains(hs));
            let serial = serials_of(d).any(|s| mem.serials.contains(s));
            (hw || serial).then(|| (p.id.clone(), if mem.manual { MatchSource::Manual } else { MatchSource::Remembered }))
        });
        let by_ip = d.axihub.as_ref().filter(|a| a.source == IdentitySource::IpAddress).map(|a| a.device_id.clone()).filter(|id| is_paired(id));
        let chosen = match (from_file, remembered, by_ip) {
            (Some(id), _, _) => Some((id, MatchSource::File)),
            (None, Some((id, src)), _) => Some((id, src)),
            (None, None, Some(id)) => Some((id, MatchSource::Ip)),
            _ => None,
        };
        if let Some((id, src)) = chosen {
            candidates.push((d, id, src));
        }
    }
    candidates.sort_by_key(|(d, _, src)| (src.rank(), !d.is_online(), d.connection != ConnectionType::Usb));
    let mut taken: Vec<String> = Vec::new();
    let mut out = Matches::new();
    for (d, id, src) in candidates {
        if taken.contains(&id) {
            continue;
        }
        taken.push(id.clone());
        out.insert(d.serial.clone(), (id, src));
    }
    out
}

/// What should be remembered after a match by the file or by address: the device's serials, so
/// it is recognised later without the file (an older app) or the address (it moved networks).
/// Returns the paired IDs whose memory changed.
pub fn learn(prefs: &mut BTreeMap<String, DevicePrefs>, adb: &[DeviceInfo], matches: &Matches) -> Vec<String> {
    let mut changed = Vec::new();
    for d in adb {
        let Some((id, src)) = matches.get(&d.serial) else { continue };
        if !matches!(src, MatchSource::File | MatchSource::Ip) || !d.is_online() {
            continue;
        }
        let mut did = false;
        if let Some(hs) = &d.hardware_serial {
            // A file match is authoritative: the serial belongs to this device and no other.
            if *src == MatchSource::File {
                for (other, mem) in prefs.iter_mut() {
                    if other != id && mem.hardware_serials.contains(hs) {
                        mem.hardware_serials.retain(|x| x != hs);
                        mem.serials.retain(|s| !serials_of(d).any(|t| t == s));
                        changed.push(other.clone());
                    }
                }
            }
            let mem = prefs.entry(id.clone()).or_default();
            if !mem.hardware_serials.contains(hs) {
                mem.hardware_serials.push(hs.clone());
                did = true;
            }
        }
        let mem = prefs.entry(id.clone()).or_default();
        for s in serials_of(d) {
            // ip:port serials change every time wireless debugging restarts; not worth keeping.
            if d.connection == ConnectionType::WirelessTcpIp && s == &d.serial {
                continue;
            }
            if !mem.serials.contains(s) {
                mem.serials.push(s.clone());
                did = true;
            }
        }
        if did {
            changed.push(id.clone());
        }
    }
    changed.sort();
    changed.dedup();
    changed
}

/// Whether the device runs HarmonyOS, as far as the library knows: `Some(true)` when it says so,
/// `Some(false)` when its properties were read (an API level came back) and it does not, `None`
/// when they were not read (the flag is then false by default, which proves nothing).
pub fn harmony_of(d: &DeviceInfo) -> Option<bool> {
    if d.harmonyos {
        Some(true)
    } else {
        d.api_level.map(|_| false)
    }
}

/// Facts about a device worth keeping while it is not connected (to suggest the right route).
pub fn facts_of(d: &DeviceInfo, previous: Option<&DeviceFacts>) -> DeviceFacts {
    let prev = previous.cloned().unwrap_or_default();
    let harmony = harmony_of(d);
    DeviceFacts {
        manufacturer: d.manufacturer.clone().or(prev.manufacturer),
        model: d.model.clone().or(prev.model),
        android_version: d.android_version.clone().or(prev.android_version),
        api_level: d.api_level.or(prev.api_level),
        harmony: harmony.or(prev.harmony),
        wireless_seen: prev.wireless_seen || d.connection != ConnectionType::Usb || d.alternate_serials.iter().any(|s| s.contains("._adb-tls-connect._tcp") || s.contains(':')),
        usb_seen: prev.usb_seen || d.connection == ConnectionType::Usb,
    }
}

// ---------------------------------------------------------------- readiness

/// How to connect a device that is not reachable over adb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// Wireless debugging (Android 11 or newer, and not HarmonyOS); a cable also works.
    Wireless,
    /// A cable only: the device has no wireless debugging.
    Cable,
    /// Not known yet: offer both.
    Either,
}

pub fn suggested_route(facts: Option<&DeviceFacts>) -> Route {
    let Some(f) = facts else { return Route::Either };
    if f.harmony == Some(true) {
        return Route::Cable;
    }
    if f.wireless_seen {
        return Route::Wireless;
    }
    match f.api_level {
        Some(api) if api < 30 => Route::Cable,
        Some(_) => Route::Wireless,
        None => Route::Either,
    }
}

/// An adb device that is connected but not known to be any paired device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub serial: String,
    pub label: String,
    pub connection: ConnKind,
    /// "online", "unauthorized", "offline", "no_permissions", "other".
    pub state: String,
    /// Online, so the user can say which device it is.
    pub assignable: bool,
    pub summary: Option<String>,
    pub action: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnKind {
    Usb,
    Wireless,
}

pub fn conn_kind(c: ConnectionType) -> ConnKind {
    match c {
        ConnectionType::Usb => ConnKind::Usb,
        _ => ConnKind::Wireless,
    }
}

pub fn state_name(s: &DeviceState) -> &'static str {
    match s {
        DeviceState::Online => "online",
        DeviceState::Unauthorized => "unauthorized",
        DeviceState::Offline => "offline",
        DeviceState::NoPermissions => "no_permissions",
        DeviceState::Other(_) => "other",
    }
}

pub fn candidate_of(d: &DeviceInfo) -> Candidate {
    Candidate {
        serial: d.serial.clone(),
        label: d.display_name(),
        connection: conn_kind(d.connection),
        state: state_name(&d.state).to_string(),
        assignable: d.is_online(),
        summary: d.problem.as_ref().map(|p| p.summary.clone()),
        action: d.problem.as_ref().map(|p| p.action.clone()),
    }
}

/// The tools as far as readiness needs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsGate {
    Ready,
    Missing,
    Fetching,
    Unsupported,
}

/// The adb server as far as readiness needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdbGate {
    Running,
    Starting,
    Problem,
}

/// Whether one paired device can be mirrored now, and if not, why and what to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Readiness {
    /// This computer's platform has no pinned tools.
    Unsupported,
    /// The scrcpy and adb bundle has not been downloaded (or is downloading).
    NoTools,
    /// adb is starting.
    Starting,
    /// The adb server could not be used; the app-wide state says why.
    AdbProblem,
    /// Not reachable over adb. `route` is the way to suggest; `candidates` are connected devices
    /// that are not known to be any paired device (one of them may be this one).
    NotConnected { route: Route, candidates: Vec<Candidate> },
    /// Connected, but it has not allowed this computer.
    Unauthorized { connection: ConnKind, action: String },
    /// Connected but not answering, or not usable (no permission, recovery mode...).
    Problem { connection: ConnKind, summary: String, action: String },
    /// One click opens the screen.
    Ready { connection: ConnKind },
}

pub fn readiness(
    tools: ToolsGate,
    adb: AdbGate,
    matched: Option<&DeviceInfo>,
    unmatched: &[&DeviceInfo],
    facts: Option<&DeviceFacts>,
) -> Readiness {
    match tools {
        ToolsGate::Unsupported => return Readiness::Unsupported,
        ToolsGate::Missing | ToolsGate::Fetching => return Readiness::NoTools,
        ToolsGate::Ready => {}
    }
    match adb {
        AdbGate::Starting => return Readiness::Starting,
        AdbGate::Problem => return Readiness::AdbProblem,
        AdbGate::Running => {}
    }
    let Some(d) = matched else {
        return Readiness::NotConnected { route: suggested_route(facts), candidates: unmatched.iter().map(|d| candidate_of(d)).collect() };
    };
    let connection = conn_kind(d.connection);
    let problem = || d.problem.clone().map(|p| (p.summary, p.action)).unwrap_or_else(|| ("It is not ready.".into(), String::new()));
    match &d.state {
        DeviceState::Online => Readiness::Ready { connection },
        DeviceState::Unauthorized => Readiness::Unauthorized { connection, action: problem().1 },
        _ => {
            let (summary, action) = problem();
            Readiness::Problem { connection, summary, action }
        }
    }
}

// ---------------------------------------------------------------- window placement

/// A saved window placement is used again only if enough of it is on a screen that exists now.
pub fn placement_visible(g: (i32, i32, u32, u32), screens: &[(i32, i32, i32, i32)]) -> bool {
    let (x, y, w, h) = (g.0, g.1, g.2 as i32, g.3 as i32);
    if w < 100 || h < 100 {
        return false;
    }
    screens.iter().any(|&(l, t, r, b)| {
        let iw = (x + w).min(r) - x.max(l);
        let ih = (y + h).min(b) - y.max(t);
        iw >= 120 && ih >= 120
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axihub_devicetools::{AxihubIdentity, DeviceProblem, IdentityStatus, WirelessSupport};

    const PHONE: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
    const TABLET: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

    fn dev(serial: &str, conn: ConnectionType, state: DeviceState) -> DeviceInfo {
        let problem = match state {
            DeviceState::Unauthorized => Some(DeviceProblem { summary: "not authorised".into(), action: "Tap Allow".into() }),
            DeviceState::Offline => Some(DeviceProblem { summary: "offline".into(), action: "Replug".into() }),
            _ => None,
        };
        DeviceInfo {
            serial: serial.into(),
            connection: conn,
            state,
            manufacturer: Some("HUAWEI".into()),
            model: Some("SLG-W09".into()),
            product: None,
            android_version: Some("12".into()),
            api_level: Some(31),
            hardware_serial: Some(serial.into()),
            addresses: vec![],
            problem,
            alternate_serials: vec![],
            axihub: None,
            identity_status: IdentityStatus::NotChecked,
            harmonyos: false,
            wireless_debugging: WirelessSupport::Unknown,
        }
    }

    fn with_identity(mut d: DeviceInfo, id: &str, source: IdentitySource) -> DeviceInfo {
        d.axihub = Some(AxihubIdentity { device_id: id.into(), name: None, app_version: None, source });
        d
    }

    fn paired() -> Vec<PairedRef> {
        vec![
            PairedRef { id: PHONE.into(), name: "Pixel phone".into(), addresses: vec![] },
            PairedRef { id: TABLET.into(), name: "MatePad tablet".into(), addresses: vec![] },
        ]
    }

    #[test]
    fn the_cores_addresses_become_known_devices() {
        let mut refs = paired();
        // A device the core knows no address for is left out.
        refs[0].addresses = vec!["192.0.2.27".into(), "2001:db8::27".into()];
        let known = known_devices(&refs);
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].device_id, PHONE);
        assert_eq!(known[0].name.as_deref(), Some("Pixel phone"));
        assert_eq!(known[0].addresses, vec!["192.0.2.27", "2001:db8::27"]);
    }

    #[test]
    fn harmony_comes_from_the_library() {
        let mut d = dev("S", ConnectionType::Usb, DeviceState::Online);
        assert_eq!(harmony_of(&d), Some(false), "properties were read: an API level is there");
        d.harmonyos = true;
        assert_eq!(harmony_of(&d), Some(true));
        d.harmonyos = false;
        d.api_level = None;
        assert_eq!(harmony_of(&d), None, "properties not read: unknown, not 'no'");
    }

    #[test]
    fn file_beats_memory_and_address() {
        let phone = with_identity(dev("adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp", ConnectionType::WirelessMdns, DeviceState::Online), PHONE, IdentitySource::File);
        let tablet = with_identity(dev("TABLET0SERIAL001", ConnectionType::Usb, DeviceState::Online), TABLET, IdentitySource::IpAddress);
        let m = match_devices(&[phone, tablet], &paired(), &BTreeMap::new());
        assert_eq!(m.get("adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp"), Some(&(PHONE.to_string(), MatchSource::File)));
        assert_eq!(m.get("TABLET0SERIAL001"), Some(&(TABLET.to_string(), MatchSource::Ip)));
    }

    #[test]
    fn remembered_serial_matches_an_unauthorised_device() {
        let tablet = dev("TABLET0SERIAL001", ConnectionType::Usb, DeviceState::Unauthorized);
        let mut prefs = BTreeMap::new();
        prefs.insert(TABLET.to_string(), DevicePrefs { serials: vec!["TABLET0SERIAL001".into()], ..Default::default() });
        let m = match_devices(&[tablet], &paired(), &prefs);
        assert_eq!(m.get("TABLET0SERIAL001"), Some(&(TABLET.to_string(), MatchSource::Remembered)));
        prefs.get_mut(TABLET).unwrap().manual = true;
        let m = match_devices(&[dev("TABLET0SERIAL001", ConnectionType::Usb, DeviceState::Online)], &paired(), &prefs);
        assert_eq!(m.get("TABLET0SERIAL001").map(|x| x.1), Some(MatchSource::Manual));
    }

    #[test]
    fn identity_of_an_unpaired_device_is_ignored() {
        let other = with_identity(dev("X1", ConnectionType::Usb, DeviceState::Online), &"ab".repeat(32), IdentitySource::File);
        assert!(match_devices(&[other], &paired(), &BTreeMap::new()).is_empty());
    }

    #[test]
    fn two_claims_on_one_device_keep_the_better() {
        let a = with_identity(dev("A", ConnectionType::Usb, DeviceState::Online), PHONE, IdentitySource::IpAddress);
        let b = with_identity(dev("B", ConnectionType::WirelessMdns, DeviceState::Online), PHONE, IdentitySource::File);
        let m = match_devices(&[a, b], &paired(), &BTreeMap::new());
        assert_eq!(m.len(), 1);
        assert_eq!(m.get("B").map(|x| x.1), Some(MatchSource::File));
    }

    #[test]
    fn learning_remembers_serials_and_moves_them_on_a_file_match() {
        let mut prefs = BTreeMap::new();
        prefs.insert(TABLET.to_string(), DevicePrefs { hardware_serials: vec!["HW1".into()], serials: vec!["HW1".into()], manual: true, ..Default::default() });
        let mut phone = with_identity(dev("adb-1._adb-tls-connect._tcp", ConnectionType::WirelessMdns, DeviceState::Online), PHONE, IdentitySource::File);
        phone.hardware_serial = Some("HW1".into());
        phone.alternate_serials = vec!["10.0.0.27:37013".into()];
        let m = match_devices(std::slice::from_ref(&phone), &paired(), &prefs);
        assert_eq!(m.get(&phone.serial).map(|x| x.1), Some(MatchSource::File));
        let changed = learn(&mut prefs, &[phone], &m);
        assert_eq!(changed.len(), 2);
        assert!(prefs[TABLET].hardware_serials.is_empty());
        assert_eq!(prefs[PHONE].hardware_serials, vec!["HW1"]);
        assert!(prefs[PHONE].serials.contains(&"adb-1._adb-tls-connect._tcp".to_string()));
        // Learning twice changes nothing.
        let phone2 = with_identity(dev("adb-1._adb-tls-connect._tcp", ConnectionType::WirelessMdns, DeviceState::Online), PHONE, IdentitySource::File);
        let mut p2 = phone2.clone();
        p2.hardware_serial = Some("HW1".into());
        let m2 = match_devices(std::slice::from_ref(&p2), &paired(), &prefs);
        assert!(learn(&mut prefs, &[p2], &m2).is_empty());
    }

    #[test]
    fn routes() {
        assert_eq!(suggested_route(None), Route::Either);
        let harmony = DeviceFacts { harmony: Some(true), api_level: Some(31), ..Default::default() };
        assert_eq!(suggested_route(Some(&harmony)), Route::Cable);
        let old = DeviceFacts { api_level: Some(29), ..Default::default() };
        assert_eq!(suggested_route(Some(&old)), Route::Cable);
        let seen = DeviceFacts { wireless_seen: true, ..Default::default() };
        assert_eq!(suggested_route(Some(&seen)), Route::Wireless);
        let new = DeviceFacts { api_level: Some(36), harmony: Some(false), ..Default::default() };
        assert_eq!(suggested_route(Some(&new)), Route::Wireless);
    }

    #[test]
    fn readiness_in_order() {
        let online = dev("S", ConnectionType::Usb, DeviceState::Online);
        let unauth = dev("S", ConnectionType::Usb, DeviceState::Unauthorized);
        let offline = dev("S", ConnectionType::WirelessMdns, DeviceState::Offline);
        assert_eq!(readiness(ToolsGate::Unsupported, AdbGate::Running, None, &[], None), Readiness::Unsupported);
        assert_eq!(readiness(ToolsGate::Missing, AdbGate::Running, Some(&online), &[], None), Readiness::NoTools);
        assert_eq!(readiness(ToolsGate::Fetching, AdbGate::Running, None, &[], None), Readiness::NoTools);
        assert_eq!(readiness(ToolsGate::Ready, AdbGate::Problem, Some(&online), &[], None), Readiness::AdbProblem);
        assert_eq!(readiness(ToolsGate::Ready, AdbGate::Starting, None, &[], None), Readiness::Starting);
        assert_eq!(readiness(ToolsGate::Ready, AdbGate::Running, Some(&online), &[], None), Readiness::Ready { connection: ConnKind::Usb });
        assert_eq!(
            readiness(ToolsGate::Ready, AdbGate::Running, Some(&unauth), &[], None),
            Readiness::Unauthorized { connection: ConnKind::Usb, action: "Tap Allow".into() }
        );
        assert!(matches!(
            readiness(ToolsGate::Ready, AdbGate::Running, Some(&offline), &[], None),
            Readiness::Problem { connection: ConnKind::Wireless, .. }
        ));
        let stranger = dev("Z", ConnectionType::Usb, DeviceState::Unauthorized);
        match readiness(ToolsGate::Ready, AdbGate::Running, None, &[&stranger], Some(&DeviceFacts { harmony: Some(true), ..Default::default() })) {
            Readiness::NotConnected { route, candidates } => {
                assert_eq!(route, Route::Cable);
                assert_eq!(candidates.len(), 1);
                assert!(!candidates[0].assignable);
                assert_eq!(candidates[0].state, "unauthorized");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn facts_accumulate() {
        let usb = dev("S", ConnectionType::Usb, DeviceState::Online);
        let mut harmonyos = usb.clone();
        harmonyos.harmonyos = true;
        let f = facts_of(&harmonyos, None);
        assert!(f.usb_seen && !f.wireless_seen);
        assert_eq!(f.harmony, Some(true));
        let wl = dev("adb-x._adb-tls-connect._tcp", ConnectionType::WirelessMdns, DeviceState::Online);
        let mut unread = wl.clone();
        unread.api_level = None;
        let f2 = facts_of(&unread, Some(&f));
        assert!(f2.usb_seen && f2.wireless_seen);
        // Not read this time: what was known stays.
        assert_eq!(f2.harmony, Some(true));
        // Read again, and no longer HarmonyOS: the answer follows the device.
        assert_eq!(facts_of(&wl, Some(&f)).harmony, Some(false));
    }

    #[test]
    fn placements_off_screen_are_dropped() {
        let screens = [(0, 0, 1920, 1080), (1920, 0, 3840, 1080)];
        assert!(placement_visible((100, 80, 400, 860), &screens));
        assert!(placement_visible((3700, 100, 400, 800), &screens));
        assert!(!placement_visible((5000, 100, 400, 800), &screens));
        assert!(!placement_visible((-390, 100, 400, 800), &screens));
        assert!(!placement_visible((100, 100, 50, 800), &screens));
    }
}
