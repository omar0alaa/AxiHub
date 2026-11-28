//! Listing devices, watching for changes, wireless discovery, pairing and connecting.

use crate::adb::Adb;
use crate::error::{Error, Result};
use crate::identity::{AxihubIdentity, IdentityStatus};
use crate::wireless::{WirelessSupport, detect_harmonyos, wireless_support};
use crate::parse::{
    ConnectOutcome, PairOutcome, RawDevice, ServiceKind, WirelessService, parse_connect_output,
    parse_devices, parse_getprop, parse_ip_addrs, parse_mdns_services, parse_pair_output,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

const DETAIL_SENTINEL: &str = "@@AXIHUB-IP@@";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionType {
    Usb,
    /// Wireless debugging, listed by adb under its mDNS name (`adb-XXXX._adb-tls-connect._tcp`).
    WirelessMdns,
    /// Wireless, listed as `ip:port` (after `adb connect` or `adb tcpip`).
    WirelessTcpIp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "text", rename_all = "snake_case")]
pub enum DeviceState {
    /// Ready: authorised and answering.
    Online,
    Unauthorized,
    Offline,
    NoPermissions,
    /// Any other state adb reports (recovery, bootloader, sideload, ...).
    Other(String),
}

/// What is wrong with a device that is not ready, and what the user should do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProblem {
    pub summary: String,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// The adb serial (what `-s` takes).
    pub serial: String,
    pub connection: ConnectionType,
    pub state: DeviceState,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub product: Option<String>,
    /// For example `16`.
    pub android_version: Option<String>,
    pub api_level: Option<u32>,
    /// The device's own serial number (`ro.serialno`). The same hardware seen over USB and
    /// over wireless debugging has the same one; used to merge the two entries.
    pub hardware_serial: Option<String>,
    /// Non-loopback IPv4 addresses of the device (only for online devices).
    pub addresses: Vec<String>,
    pub problem: Option<DeviceProblem>,
    /// Other adb serials that turned out to be this same device (for example it is plugged
    /// in and also on wireless debugging). `serial` is the preferred one: USB first.
    pub alternate_serials: Vec<String>,
    /// The AxiHub identity, once [`Adb::resolve_identities`] has run.
    pub axihub: Option<AxihubIdentity>,
    pub identity_status: IdentityStatus,
    /// Whether the device runs HarmonyOS (the system property `hw_sc.build.platform.version` is
    /// set, and `hw_sc.build.os.enable` does not say otherwise). False when the properties have
    /// not been read (see [`Adb::device_details`]).
    #[serde(default)]
    pub harmonyos: bool,
    /// Whether this device has Android's Wireless debugging, worked out from `harmonyos` and
    /// the API level without changing anything on the device. See [`WirelessSupport`].
    #[serde(default)]
    pub wireless_debugging: WirelessSupport,
}

impl DeviceState {
    /// A short phrase for "device X is ...": `unauthorised`, `offline`, `in 'recovery' mode`.
    pub fn label(&self) -> String {
        match self {
            DeviceState::Online => "online".into(),
            DeviceState::Unauthorized => "unauthorised".into(),
            DeviceState::Offline => "offline".into(),
            DeviceState::NoPermissions => "not accessible (no permissions)".into(),
            DeviceState::Other(s) => format!("in '{s}' mode"),
        }
    }
}

impl DeviceInfo {
    pub fn is_online(&self) -> bool {
        self.state == DeviceState::Online
    }
    /// A short label for lists: manufacturer and model.
    pub fn display_name(&self) -> String {
        match (&self.manufacturer, &self.model) {
            (Some(m), Some(model)) if !model.to_lowercase().starts_with(&m.to_lowercase()) => format!("{m} {model}"),
            (_, Some(model)) => model.clone(),
            _ => self.serial.clone(),
        }
    }
}

pub(crate) fn connection_of(serial: &str) -> ConnectionType {
    if serial.contains("._adb-tls-connect._tcp") {
        ConnectionType::WirelessMdns
    } else if serial.rsplit_once(':').is_some_and(|(h, p)| {
        p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() && (h.contains('.') || h.contains('[') || h.contains(':'))
    }) {
        ConnectionType::WirelessTcpIp
    } else {
        ConnectionType::Usb
    }
}

pub(crate) fn unauthorized_action_for(conn: ConnectionType) -> &'static str {
    match conn {
        ConnectionType::Usb => {
            "Unlock the device and tap Allow on the 'Allow USB debugging?' prompt (tick 'Always allow from this computer'). If no prompt appears, unplug and replug the cable, or use Developer options > Revoke USB debugging authorisations and connect again."
        }
        _ => {
            "This computer is not paired with the device (or the pairing expired). Pair again: on the device open Developer options > Wireless debugging > Pair device with pairing code, then pair with the address and code it shows."
        }
    }
}

pub(crate) fn offline_action_for(conn: ConnectionType) -> &'static str {
    match conn {
        ConnectionType::Usb => {
            "Unplug and replug the cable with the screen unlocked, and switch USB debugging off and on in Developer options. If it stays offline, stop the adb server and start it again."
        }
        _ => {
            "The device stopped answering. Check that wireless debugging is still switched on (Android switches it off when Wi-Fi drops or changes) and that the device is on the same network, then connect again using the address shown under Wireless debugging."
        }
    }
}

fn state_of(raw: &str) -> DeviceState {
    match raw {
        "device" => DeviceState::Online,
        "unauthorized" => DeviceState::Unauthorized,
        "offline" => DeviceState::Offline,
        s if s.starts_with("no permissions") => DeviceState::NoPermissions,
        s => DeviceState::Other(s.to_string()),
    }
}

fn problem_for(state: &DeviceState, conn: ConnectionType) -> Option<DeviceProblem> {
    match state {
        DeviceState::Online => None,
        DeviceState::Unauthorized => Some(DeviceProblem {
            summary: "The device has not authorised this computer.".into(),
            action: unauthorized_action_for(conn).into(),
        }),
        DeviceState::Offline => Some(DeviceProblem {
            summary: "adb sees the device but it is not answering (offline).".into(),
            action: offline_action_for(conn).into(),
        }),
        DeviceState::NoPermissions => Some(DeviceProblem {
            summary: "adb can see the device but is not allowed to use it.".into(),
            action: "On Linux, install the Android udev rules (or add a rule for this device's vendor ID), then replug it. On Windows this usually means a missing or generic USB driver: use wireless debugging instead, or install the maker's USB driver.".into(),
        }),
        DeviceState::Other(s) => Some(DeviceProblem {
            summary: format!("The device is in '{s}' mode, not normal Android."),
            action: "Start the device normally; mirroring needs a running Android system.".into(),
        }),
    }
}

fn basic_info(raw: &RawDevice) -> DeviceInfo {
    let connection = connection_of(&raw.serial);
    let state = state_of(&raw.state);
    let problem = problem_for(&state, connection);
    let addresses = if connection == ConnectionType::WirelessTcpIp {
        raw.serial.rsplit_once(':').map(|(h, _)| vec![h.to_string()]).unwrap_or_default()
    } else {
        Vec::new()
    };
    DeviceInfo {
        serial: raw.serial.clone(),
        connection,
        state,
        manufacturer: None,
        model: raw.model.clone(),
        product: raw.product.clone(),
        android_version: None,
        api_level: None,
        hardware_serial: None,
        addresses,
        problem,
        alternate_serials: Vec::new(),
        axihub: None,
        identity_status: IdentityStatus::NotChecked,
        harmonyos: false,
        wireless_debugging: WirelessSupport::Unknown,
    }
}

/// Merge entries that are the same hardware. USB is preferred, then mDNS, then ip:port.
pub fn dedupe_devices(devices: Vec<DeviceInfo>) -> Vec<DeviceInfo> {
    fn rank(c: ConnectionType) -> u8 {
        match c {
            ConnectionType::Usb => 0,
            ConnectionType::WirelessMdns => 1,
            ConnectionType::WirelessTcpIp => 2,
        }
    }
    let mut out: Vec<DeviceInfo> = Vec::new();
    for d in devices {
        let same = d.hardware_serial.as_ref().and_then(|hs| {
            out.iter().position(|o| o.hardware_serial.as_ref() == Some(hs) && o.is_online() && d.is_online())
        });
        match same {
            None => out.push(d),
            Some(i) => {
                let better = rank(d.connection) < rank(out[i].connection)
                    || (rank(d.connection) == rank(out[i].connection) && mdns_generation(&d.serial) > mdns_generation(&out[i].serial));
                if better {
                    let mut winner = d;
                    let loser = std::mem::replace(&mut out[i], winner.clone());
                    winner.alternate_serials.push(loser.serial.clone());
                    winner.alternate_serials.extend(loser.alternate_serials);
                    winner.addresses = merge_addrs(winner.addresses, loser.addresses);
                    out[i] = winner;
                } else {
                    out[i].alternate_serials.push(d.serial.clone());
                    out[i].addresses = merge_addrs(std::mem::take(&mut out[i].addresses), d.addresses);
                }
            }
        }
    }
    // The same wireless-debugging service listed twice: after its port changes (wireless debugging
    // switched off and on), adb lists the new advertisement as "<name> (2)" and may keep the old
    // entry. An entry whose details could not be read (no hardware serial: it did not answer) is
    // folded into the entry of the same service that did answer, so a dead duplicate never shows
    // up as a separate, unknown device.
    let mut i = 0;
    while i < out.len() {
        let twin = if out[i].hardware_serial.is_none() {
            mdns_instance(&out[i].serial).and_then(|name| out.iter().position(|o| o.hardware_serial.is_some() && mdns_instance(&o.serial) == Some(name)))
        } else {
            None
        };
        match twin {
            Some(j) => {
                let dead = out.remove(i);
                let j = if j > i { j - 1 } else { j };
                out[j].alternate_serials.push(dead.serial);
                out[j].alternate_serials.extend(dead.alternate_serials);
            }
            None => i += 1,
        }
    }
    out
}

/// The service name of a wireless-debugging serial, without adb's " (N)" suffix:
/// `adb-XYZ-abc (2)._adb-tls-connect._tcp` -> `adb-XYZ-abc`.
pub(crate) fn mdns_instance(serial: &str) -> Option<&str> {
    let name = serial.strip_suffix("._adb-tls-connect._tcp")?;
    Some(strip_generation(name).0)
}

fn strip_generation(name: &str) -> (&str, u32) {
    if let Some(open) = name.rfind(" (")
        && let Some(n) = name[open + 2..].strip_suffix(')').and_then(|n| n.parse::<u32>().ok())
    {
        return (&name[..open], n);
    }
    (name, 1)
}

/// Which advertisement of a wireless-debugging service this is (1 for the first, 2 for " (2)").
/// The newest is the one the device advertises now.
fn mdns_generation(serial: &str) -> u32 {
    serial.strip_suffix("._adb-tls-connect._tcp").map(|n| strip_generation(n).1).unwrap_or(0)
}

fn merge_addrs(mut a: Vec<String>, b: Vec<String>) -> Vec<String> {
    for x in b {
        if !a.contains(&x) {
            a.push(x);
        }
    }
    a
}

impl Adb {
    /// Devices adb currently lists, without asking each one for details (fast).
    pub async fn list_devices_basic(&self) -> Result<Vec<DeviceInfo>> {
        let o = self.run_ok(&["devices", "-l"]).await?;
        Ok(parse_devices(&o.stdout).iter().map(basic_info).collect())
    }

    /// Devices over USB and wireless debugging with model, Android version and API level,
    /// gathered in parallel. Entries for the same hardware are merged.
    ///
    /// The per-device properties (one shell round trip each) are reused for
    /// [`AdbOptions::details_ttl`](crate::AdbOptions::details_ttl) (30 s by default) while the
    /// device stays online, so listing again and again is cheap: only the `adb devices` call is
    /// repeated. Use [`Adb::list_devices_fresh`] to read them again, or
    /// [`Adb::list_devices_basic`] to skip them.
    pub async fn list_devices(&self) -> Result<Vec<DeviceInfo>> {
        let basics = self.list_devices_basic().await?;
        Ok(dedupe_devices(self.fill_details(basics, Some(self.details_ttl()), true).await))
    }

    /// Like [`Adb::list_devices`], but reads every online device's properties again now.
    pub async fn list_devices_fresh(&self) -> Result<Vec<DeviceInfo>> {
        let basics = self.list_devices_basic().await?;
        Ok(dedupe_devices(self.fill_details(basics, Some(Duration::ZERO), true).await))
    }

    /// Fill in properties for the online devices in `basics`, reusing cached entries younger
    /// than `max_age` (`None`: of any age, as long as the device stayed online). `ensure`:
    /// whether a shell call may start the adb server if it is down.
    async fn fill_details(&self, basics: Vec<DeviceInfo>, max_age: Option<Duration>, ensure: bool) -> Vec<DeviceInfo> {
        let mut set: JoinSet<(usize, DeviceInfo)> = JoinSet::new();
        let mut done: Vec<Option<DeviceInfo>> = vec![None; basics.len()];
        // Only devices that are online now keep a cache entry.
        let online: Vec<&str> = basics.iter().filter(|b| b.is_online()).map(|b| b.serial.as_str()).collect();
        self.retain_details(&online);
        for (i, b) in basics.iter().enumerate() {
            if !b.is_online() {
                done[i] = Some(b.clone());
            } else if let Some(c) = self.cached_details(&b.serial, max_age) {
                done[i] = Some(c);
            } else {
                let (adb, b) = (self.clone(), b.clone());
                set.spawn(async move { (i, adb.device_details_inner(b, ensure).await) });
            }
        }
        while let Some(r) = set.join_next().await {
            if let Ok((i, d)) = r {
                done[i] = Some(d);
            }
        }
        done.into_iter().zip(basics).map(|(d, b)| d.unwrap_or(b)).collect()
    }

    /// Fill in model, Android version, API level, hardware serial, IP addresses, whether the
    /// device is HarmonyOS and whether it has wireless debugging, from one shell round trip, and
    /// remember the result for [`Adb::list_devices`]. `d` is usually an entry of
    /// [`Adb::list_devices_basic`]. Failures leave the fields empty rather than failing.
    pub async fn device_details(&self, d: DeviceInfo) -> DeviceInfo {
        self.device_details_inner(d, true).await
    }

    async fn device_details_inner(&self, mut d: DeviceInfo, ensure: bool) -> DeviceInfo {
        let cmd = format!("getprop; echo {DETAIL_SENTINEL}; ip -o -4 addr show 2>/dev/null");
        let Ok(o) = self.shell_inner(&d.serial, &cmd, self.options().timeout, ensure).await else { return d };
        if !o.success {
            return d;
        }
        let (props_text, ip_text) = o.stdout.split_once(DETAIL_SENTINEL).unwrap_or((&o.stdout, ""));
        let props = parse_getprop(props_text);
        let get = |k: &str| props.get(k).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        d.manufacturer = get("ro.product.manufacturer").or(d.manufacturer);
        d.model = get("ro.product.model").or(d.model);
        d.product = get("ro.product.name").or(d.product);
        d.android_version = get("ro.build.version.release");
        d.api_level = get("ro.build.version.sdk").and_then(|s| s.parse().ok());
        d.hardware_serial = get("ro.serialno");
        d.addresses = merge_addrs(d.addresses, parse_ip_addrs(ip_text));
        d.harmonyos = detect_harmonyos(&props);
        d.wireless_debugging = wireless_support(d.harmonyos, d.api_level);
        self.cache_details(&d);
        d
    }

    /// Wireless-debugging services visible on the network, using adb's own mDNS discovery.
    pub async fn discover_wireless(&self) -> Result<Vec<WirelessService>> {
        self.ensure_server().await?;
        let chk = self.run(&["mdns", "check"], Duration::from_secs(10)).await?;
        let text = chk.combined();
        if !chk.success || text.to_lowercase().contains("unavailable") {
            return Err(Error::DiscoveryUnavailable(format!(
                "adb's mDNS discovery does not work on this machine ({text}). Pair and connect by typing the address shown on the device instead."
            )));
        }
        let o = self.run(&["mdns", "services"], Duration::from_secs(10)).await?;
        if !o.success {
            return Err(Error::DiscoveryUnavailable(o.combined()));
        }
        Ok(parse_mdns_services(&o.stdout))
    }

    /// Pair with a device using the address and 6-digit code from its pairing dialog.
    pub async fn pair(&self, address: &str, code: &str) -> Result<PairResult> {
        validate_address(address)?;
        if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
            return Err(Error::InvalidArgument("the pairing code is 6 digits".into()));
        }
        self.ensure_server().await?;
        let o = self.run(&["pair", address, code], Duration::from_secs(30)).await?;
        match parse_pair_output(&o.combined()) {
            PairOutcome::Paired { message } => Ok(PairResult { address: address.to_string(), message }),
            PairOutcome::Failed { reason } => Err(Error::PairFailed {
                message: format!(
                    "{reason}. Check that the pairing dialog is still open on the device (Developer options > Wireless debugging > Pair device with pairing code), that the address and port are the ones in that dialog (not the port on the main Wireless debugging screen), and that the code is the current one."
                ),
            }),
        }
    }

    /// `adb connect host:port`.
    pub async fn connect(&self, address: &str) -> Result<ConnectResult> {
        validate_address(address)?;
        self.ensure_server().await?;
        let o = self.run(&["connect", address], Duration::from_secs(12)).await.map_err(|e| match e {
            Error::Timeout { .. } => Error::ConnectFailed {
                address: address.into(),
                message: "no answer within 12 s. The address is unreachable or the port is stale: wireless debugging picks a new port after every restart or toggle, so read the current one on the device or from discovery".into(),
            },
            other => other,
        })?;
        match parse_connect_output(&o.combined()) {
            ConnectOutcome::Connected => Ok(ConnectResult { address: address.into(), already_connected: false }),
            ConnectOutcome::AlreadyConnected => Ok(ConnectResult { address: address.into(), already_connected: true }),
            ConnectOutcome::Failed { reason } => {
                Err(Error::ConnectFailed { address: address.into(), message: reason })
            }
        }
    }

    /// `adb disconnect host:port`.
    pub async fn disconnect(&self, address: &str) -> Result<()> {
        validate_address(address)?;
        self.run_ok(&["disconnect", address]).await.map(|_| ())
    }

    /// Wait until `serial` is listed as online, or return the reason it is not.
    pub async fn wait_for_online(&self, serial: &str, timeout: Duration) -> Result<DeviceInfo> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let list = self.list_devices_basic().await?;
            if let Some(d) = list.iter().find(|d| d.serial == serial) {
                if d.is_online() {
                    return Ok(self.device_details(d.clone()).await);
                }
                if tokio::time::Instant::now() >= deadline {
                    let action = d.problem.as_ref().map(|p| p.action.clone()).unwrap_or_default();
                    return Err(Error::DeviceNotReady { serial: serial.into(), state: d.state.label(), action });
                }
            } else if tokio::time::Instant::now() >= deadline {
                return Err(Error::DeviceNotFound(serial.into()));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// Check that `serial` is usable now; return the specific error (with what to do) if not.
    pub(crate) async fn require_online(&self, serial: &str) -> Result<()> {
        let list = self.list_devices_basic().await?;
        match list.iter().find(|d| d.serial == serial) {
            None => Err(Error::DeviceNotFound(serial.into())),
            Some(d) => match &d.problem {
                None => Ok(()),
                Some(p) => Err(Error::DeviceNotReady { serial: serial.into(), state: d.state.label(), action: p.action.clone() }),
            },
        }
    }

    /// Watch for devices appearing, changing state and disappearing, polling every `interval`
    /// and starting the adb server whenever it is down (and then telling you with
    /// [`DeviceEvent::ServerStarted`]). See [`Adb::watch_devices_with`] to leave a stopped server
    /// alone.
    pub fn watch_devices(&self, interval: Duration) -> DeviceWatcher {
        self.watch_devices_with(WatchOptions { interval, ..WatchOptions::default() })
    }

    /// Watch for devices appearing, changing state and disappearing. The first events are
    /// `Added` for every device already present. Dropping the returned watcher stops it.
    ///
    /// A device's properties are read once while it stays online (not every poll). With
    /// [`WatchOptions::restart_server`] the watcher starts the adb server whenever it is down
    /// and emits [`DeviceEvent::ServerStarted`]; without it, a down server is only reported
    /// ([`DeviceEvent::ServerStopped`], then `Removed` for every device) and the watcher goes on
    /// looking, never starting anything itself.
    pub fn watch_devices_with(&self, opts: WatchOptions) -> DeviceWatcher {
        let (tx, rx) = mpsc::channel(64);
        let adb = self.clone();
        let task = tokio::spawn(async move {
            let port = adb.port();
            let mut known: HashMap<String, DeviceInfo> = HashMap::new(); // by serial, merged view
            let mut last_error: Option<String> = None;
            let mut stopped_reported = false;
            loop {
                let mut events = Vec::new();
                // 1. The server: start it, or only look at it.
                let mut usable = true;
                if opts.restart_server {
                    match adb.ensure_server().await {
                        Ok(st) => {
                            if st.started {
                                events.push(DeviceEvent::ServerStarted { port, replaced: st.replaced });
                            }
                        }
                        Err(e) => {
                            usable = false;
                            report_error(&mut last_error, &mut events, e.to_string());
                        }
                    }
                } else {
                    let st = adb.server_status().await;
                    if !st.running {
                        usable = false;
                        if !stopped_reported {
                            stopped_reported = true;
                            events.push(DeviceEvent::ServerStopped { port });
                            let mut gone: Vec<String> = known.keys().cloned().collect();
                            gone.sort();
                            events.extend(gone.into_iter().map(|serial| DeviceEvent::Removed { serial }));
                            known.clear();
                            adb.retain_details(&[]);
                        }
                    } else if st.compatible == Some(false) {
                        usable = false;
                        let msg = format!(
                            "the adb server on port {port} speaks protocol {}, the bundled adb {}; it was left alone",
                            st.server_protocol.unwrap_or(0),
                            st.bundled_protocol.unwrap_or(0)
                        );
                        report_error(&mut last_error, &mut events, msg);
                    } else {
                        stopped_reported = false;
                    }
                }
                // 2. The devices.
                if usable {
                    let listing = if opts.restart_server {
                        adb.list_devices_basic().await
                    } else {
                        adb.query_devices_no_start().await.map(|t| parse_devices(&t).iter().map(basic_info).collect())
                    };
                    match listing {
                        Ok(basics) => {
                            last_error = None;
                            let filled = adb.fill_details(basics, None, opts.restart_server).await;
                            let now: HashMap<String, DeviceInfo> =
                                dedupe_devices(filled).into_iter().map(|d| (d.serial.clone(), d)).collect();
                            for (s, d) in &now {
                                match known.get(s) {
                                    None => events.push(DeviceEvent::Added(d.clone())),
                                    Some(old) if old != d => events.push(DeviceEvent::Changed(d.clone())),
                                    _ => {}
                                }
                            }
                            for s in known.keys() {
                                if !now.contains_key(s) {
                                    events.push(DeviceEvent::Removed { serial: s.clone() });
                                }
                            }
                            known = now;
                        }
                        // The server died between the status check and the query: the next
                        // round reports it as stopped, not as an error.
                        Err(_) if !opts.restart_server && !adb.server_status().await.running => {}
                        Err(e) => report_error(&mut last_error, &mut events, e.to_string()),
                    }
                }
                for e in events {
                    if tx.send(e).await.is_err() {
                        return;
                    }
                }
                tokio::time::sleep(opts.interval).await;
            }
        });
        DeviceWatcher { rx, task }
    }
}

/// Queue an `Error` event unless the same message was the last one reported.
fn report_error(last: &mut Option<String>, events: &mut Vec<DeviceEvent>, msg: String) {
    if last.as_deref() != Some(&msg) {
        *last = Some(msg.clone());
        events.push(DeviceEvent::Error { message: msg });
    }
}

/// How [`Adb::watch_devices_with`] behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchOptions {
    /// Time between polls of the device list.
    pub interval: Duration,
    /// Start the adb server when it is down (and report it with `ServerStarted`). With `false`
    /// the watcher never starts or replaces a server: it reports `ServerStopped` and keeps
    /// watching, and picks up devices again when someone else starts one. Default `true`.
    pub restart_server: bool,
}

impl Default for WatchOptions {
    fn default() -> Self {
        WatchOptions { interval: Duration::from_secs(1), restart_server: true }
    }
}

fn validate_address(address: &str) -> Result<()> {
    let ok = address.rsplit_once(':').is_some_and(|(h, p)| {
        !h.is_empty() && p.parse::<u16>().is_ok() && !h.contains(char::is_whitespace)
    });
    if ok {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!("'{address}' is not a host:port address")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairResult {
    pub address: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectResult {
    pub address: String,
    pub already_connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DeviceEvent {
    Added(DeviceInfo),
    /// State, details or addresses changed.
    Changed(DeviceInfo),
    Removed { serial: String },
    /// The adb server could not be reached or started. Reported once per distinct message;
    /// watching continues.
    Error { message: String },
    /// The watcher found the adb server down and started it (only with
    /// [`WatchOptions::restart_server`]); `replaced`: a server with another protocol version had
    /// been stopped first. The devices follow as `Added` events.
    ServerStarted { port: u16, replaced: bool },
    /// The adb server is not running and the watcher was told not to start it. Sent once per
    /// outage, followed by `Removed` for every device that was known.
    ServerStopped { port: u16 },
}

/// Receives [`DeviceEvent`]s. Dropping it stops the watch.
pub struct DeviceWatcher {
    rx: mpsc::Receiver<DeviceEvent>,
    task: tokio::task::JoinHandle<()>,
}

impl DeviceWatcher {
    pub async fn next(&mut self) -> Option<DeviceEvent> {
        self.rx.recv().await
    }
}

impl Drop for DeviceWatcher {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Connect services only, as `(name, address)`, for callers that want to offer a list.
pub fn connect_services(all: &[WirelessService]) -> Vec<&WirelessService> {
    all.iter().filter(|s| s.kind == ServiceKind::Connect).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(serial: &str, hw: Option<&str>) -> DeviceInfo {
        let raw = RawDevice {
            serial: serial.into(),
            state: "device".into(),
            model: None,
            product: None,
            transport_id: None,
            usb_path: None,
        };
        let mut d = basic_info(&raw);
        d.hardware_serial = hw.map(|s| s.into());
        d
    }

    #[test]
    fn connection_types() {
        assert_eq!(connection_of("TABLET0SERIAL001"), ConnectionType::Usb);
        assert_eq!(connection_of("adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp"), ConnectionType::WirelessMdns);
        assert_eq!(connection_of("10.0.0.27:37013"), ConnectionType::WirelessTcpIp);
        assert_eq!(connection_of("emulator-5554"), ConnectionType::Usb);
    }

    #[test]
    fn problems_name_the_fix() {
        let usb = problem_for(&DeviceState::Unauthorized, ConnectionType::Usb).unwrap();
        assert!(usb.action.contains("Allow USB debugging"));
        let wl = problem_for(&DeviceState::Unauthorized, ConnectionType::WirelessMdns).unwrap();
        assert!(wl.action.contains("Pair"));
        let off = problem_for(&DeviceState::Offline, ConnectionType::WirelessTcpIp).unwrap();
        assert!(off.action.contains("wireless debugging"));
        assert!(problem_for(&DeviceState::Online, ConnectionType::Usb).is_none());
        assert!(problem_for(&state_of("no permissions; see [x]"), ConnectionType::Usb).is_some());
        assert!(matches!(state_of("recovery"), DeviceState::Other(_)));
    }

    #[test]
    fn same_hardware_is_merged_preferring_usb() {
        let mut wl = dev("adb-ABC._adb-tls-connect._tcp", Some("ABC"));
        wl.addresses = vec!["10.0.0.27".into()];
        let usb = dev("ABC", Some("ABC"));
        let other = dev("XYZ", Some("XYZ"));
        let merged = dedupe_devices(vec![wl, other, usb]);
        assert_eq!(merged.len(), 2);
        let m = merged.iter().find(|d| d.serial == "ABC").unwrap();
        assert_eq!(m.connection, ConnectionType::Usb);
        assert_eq!(m.alternate_serials, vec!["adb-ABC._adb-tls-connect._tcp"]);
        assert_eq!(m.addresses, vec!["10.0.0.27"]);
    }

    #[test]
    fn a_wireless_service_listed_twice_keeps_the_newest_when_both_answer() {
        let old = dev("adb-AB12-xYz._adb-tls-connect._tcp", Some("AB12"));
        let new = dev("adb-AB12-xYz (2)._adb-tls-connect._tcp", Some("AB12"));
        for list in [vec![old.clone(), new.clone()], vec![new.clone(), old.clone()]] {
            let m = dedupe_devices(list);
            assert_eq!(m.len(), 1);
            assert_eq!(m[0].serial, "adb-AB12-xYz (2)._adb-tls-connect._tcp");
            assert_eq!(m[0].alternate_serials, vec!["adb-AB12-xYz._adb-tls-connect._tcp"]);
        }
    }

    #[test]
    fn a_dead_duplicate_of_a_wireless_service_is_folded_into_the_live_one() {
        // The old advertisement no longer answers, so its details (and hardware serial) are missing.
        let dead = dev("adb-AB12-xYz._adb-tls-connect._tcp", None);
        let live = dev("adb-AB12-xYz (2)._adb-tls-connect._tcp", Some("AB12"));
        let usb = dev("TAB0001", Some("TAB0001"));
        for list in [vec![dead.clone(), live.clone(), usb.clone()], vec![usb.clone(), live.clone(), dead.clone()]] {
            let m = dedupe_devices(list);
            assert_eq!(m.len(), 2, "{m:?}");
            let phone = m.iter().find(|d| d.serial.contains("AB12")).unwrap();
            assert_eq!(phone.serial, "adb-AB12-xYz (2)._adb-tls-connect._tcp");
            assert_eq!(phone.alternate_serials, vec!["adb-AB12-xYz._adb-tls-connect._tcp"]);
        }
        // Dead entries of different services stay apart (nothing answered for either).
        let m = dedupe_devices(vec![dev("adb-A-1._adb-tls-connect._tcp", None), dev("adb-B-1._adb-tls-connect._tcp", None)]);
        assert_eq!(m.len(), 2);
        assert_eq!(mdns_instance("adb-AB12-xYz (12)._adb-tls-connect._tcp"), Some("adb-AB12-xYz"));
        assert_eq!(mdns_instance("10.0.0.27:5555"), None);
        assert_eq!(mdns_generation("adb-AB12-xYz (3)._adb-tls-connect._tcp"), 3);
    }

    #[test]
    fn devices_without_hardware_serial_are_never_merged() {
        let merged = dedupe_devices(vec![dev("A", None), dev("B", None)]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn address_validation() {
        assert!(validate_address("10.0.0.27:37013").is_ok());
        assert!(validate_address("10.0.0.27").is_err());
        assert!(validate_address("host:notaport").is_err());
    }
}
