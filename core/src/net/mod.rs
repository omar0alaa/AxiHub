//! The iroh endpoint, address lookups and path reporting.
//!
//! - Address lookups are installed after `bind()` so mDNS can be rebuilt on a network change.
//! - The device name travels only in the local mDNS advertisement: the public pkarr publisher
//!   is wrapped so it never publishes user data (spike S1, finding 5). iroh's pkarr publisher
//!   already publishes only the relay URL, never IP addresses.
//! - Local-network-only mode: relays disabled, no pkarr or DNS lookup; mDNS only.
//! - Nothing here calls `Endpoint::online()`: it never returns without internet (spike S1).

pub mod lan;

use std::{
    collections::BTreeSet,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointId, RelayMode, SecretKey, TransportAddr,
    address_lookup::{
        AddressLookup, AddressLookupBuilder, DnsAddressLookup, EndpointData, Error as LookupError, Item, PkarrPublisher,
        PkarrResolver, UserData,
    },
    endpoint::{Connection, default_relay_mode, presets},
};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use n0_future::boxed::BoxStream;
use tokio::task::JoinHandle;

use crate::{protocol::ALPN, types::{DeviceType, PathKind}};

/// mDNS service name. Only AxiHub devices advertise under it (`_axihub0._udp.local.`).
pub const MDNS_SERVICE: &str = "axihub0";

/// The announcement floor passed to swarm-discovery (see `vendor/swarm-discovery/PATCH.md`):
/// this device answers a query at least this often even when enough other devices already
/// answered. Peers expire a device after roughly one second per device in the swarm without an
/// answer from it, so this keeps a device listed even when it always hears queries late.
pub const ANNOUNCE_FLOOR: Duration = Duration::from_secs(2);

/// The shortest silence after which swarm-discovery drops a peer (see
/// `vendor/swarm-discovery/PATCH.md`). Its own figure is about one second per swarm member, 2 s
/// for one other device and 3 s for two, which a few lost multicast packets exceed: a device that
/// was still announcing was dropped and rediscovered every few seconds. With answers at least
/// every 2 to 3 s (`ANNOUNCE_FLOOR`), 10 s tolerates about three lost ones in a row.
pub const PEER_EXPIRY_FLOOR: Duration = Duration::from_secs(10);

/// One mDNS instance: the lookup, the task reading its events, and why it was built.
pub(crate) struct MdnsInstance {
    pub lookup: MdnsAddressLookup,
    pub task: JoinHandle<()>,
    /// Counts up from 1 for each instance this endpoint has had.
    pub generation: u64,
    pub started_ms: u64,
    pub reason: String,
}

impl Drop for MdnsInstance {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Counters for the periodic discovery summary.
#[derive(Default)]
pub(crate) struct DiscoveryCounters {
    /// Interface listings (each one reads the operating system's interface table).
    pub interface_reads: AtomicU64,
    /// Updates of the endpoint's own address list seen by `watch_lan`.
    pub addr_updates: AtomicU64,
    /// mDNS rebuilds after the first instance.
    pub rebuilds: AtomicU64,
    /// Peers the mDNS engine reported as expired (it stopped hearing them for its grace period).
    pub expiries: AtomicU64,
}

/// One bound endpoint and the tasks that belong to it. Replaced as a whole when
/// local-network-only mode is switched.
pub(crate) struct Net {
    pub ep: Endpoint,
    pub local_only: bool,
    pub mdns_service: String,
    pub lan: Mutex<lan::LanSnapshot>,
    /// The addresses the local advertisement may list. The mDNS address filter reads it on
    /// every publish, so it can change without rebuilding mDNS.
    pub allowed: Arc<RwLock<BTreeSet<IpAddr>>>,
    /// The current mDNS instance.
    pub mdns: Mutex<Option<MdnsInstance>>,
    /// Held while mDNS is rebuilt or the LAN snapshot refreshed, so two rebuilds never overlap.
    pub mdns_rebuild: Mutex<()>,
    pub mdns_generation: AtomicU64,
    pub counters: DiscoveryCounters,
    pub tasks: Mutex<Vec<JoinHandle<()>>>,
    /// When the endpoint was bound (network health: how long a missing relay counts as connecting).
    pub started: Instant,
}

impl Net {
    pub fn new(ep: Endpoint, local_only: bool, mdns_service: String) -> Self {
        Net {
            ep,
            local_only,
            mdns_service,
            lan: Mutex::new(Default::default()),
            allowed: Arc::new(RwLock::new(BTreeSet::new())),
            mdns: Mutex::new(None),
            mdns_rebuild: Mutex::new(()),
            mdns_generation: AtomicU64::new(0),
            counters: DiscoveryCounters::default(),
            tasks: Mutex::new(vec![]),
            started: Instant::now(),
        }
    }

    pub fn add_task(&self, t: JoinHandle<()>) {
        self.tasks.lock().unwrap().push(t);
    }

    pub fn abort_tasks(&self) {
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
        drop(self.mdns.lock().unwrap().take());
    }

    /// Reads the LAN interfaces now (and counts the read).
    pub fn read_lan(&self) -> lan::LanSnapshot {
        self.counters.interface_reads.fetch_add(1, Ordering::Relaxed);
        lan::LanSnapshot::read(&self.endpoint_ips())
    }

    /// The endpoint's IP addresses, sorted, without duplicates.
    pub fn sorted_endpoint_ips(&self) -> Vec<IpAddr> {
        let mut ips = self.endpoint_ips();
        ips.sort();
        ips.dedup();
        ips
    }

    /// The addresses iroh reports for this endpoint.
    pub fn endpoint_ips(&self) -> Vec<IpAddr> {
        self.ep.addr().ip_addrs().map(|a| a.ip()).collect()
    }

    /// Bound ports and advertised addresses, for display and logs.
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.ep.addr().ip_addrs().copied().collect()
    }

    pub fn bound_port(&self) -> u16 {
        self.ep.bound_sockets().first().map(|s| s.port()).unwrap_or(0)
    }
}

/// Binds the endpoint. With `port != 0` it tries that port first and falls back to a random one
/// if it is taken.
pub async fn bind(secret: &SecretKey, local_only: bool, port: u16, advert: UserData) -> Result<Endpoint> {
    if port != 0 {
        match bind_on(secret, local_only, port, advert.clone()).await {
            Ok(ep) => return Ok(ep),
            Err(e) => tracing::warn!("binding UDP port {port} failed ({e:#}); using a random port"),
        }
    }
    bind_on(secret, local_only, 0, advert).await
}

async fn bind_on(secret: &SecretKey, local_only: bool, port: u16, advert: UserData) -> Result<Endpoint> {
    let mut b = Endpoint::builder(presets::Minimal)
        .secret_key(secret.clone())
        .alpns(vec![ALPN.to_vec()])
        .user_data_for_address_lookup(advert);
    if port != 0 {
        b = b.bind_addr(format!("0.0.0.0:{port}").as_str())?.bind_addr(format!("[::]:{port}").as_str())?;
    }
    b = b.relay_mode(if local_only { RelayMode::Disabled } else { default_relay_mode() });
    b.bind().await.context("binding the iroh endpoint")
}

/// (Re)installs every address lookup on the endpoint and returns the new mDNS lookup.
/// iroh cannot remove a single lookup, so this clears all of them and adds them again; each
/// `add` republishes the endpoint's current data to the new service. The advertisement's
/// address filter reads `net.allowed`.
pub fn install_lookups(net: &Net, lan: &lan::LanSnapshot) -> Result<MdnsAddressLookup> {
    let ep = &net.ep;
    let lookups = ep.address_lookup()?;
    lookups.clear();
    if !net.local_only {
        lookups.add(StripUserData(PkarrPublisher::n0_dns().into_address_lookup(ep)?));
        lookups.add(PkarrResolver::n0_dns().into_address_lookup(ep)?);
        lookups.add(DnsAddressLookup::n0_dns().into_address_lookup(ep)?);
    }
    let mdns = MdnsAddressLookup::builder()
        .service_name(net.mdns_service.as_str())
        .multicast_interfaces_v4(lan.ipv4.clone())
        .addr_filter(lan::addr_filter(net.allowed.clone()))
        .announce_floor(Some(ANNOUNCE_FLOOR))
        .min_peer_expiry(Some(PEER_EXPIRY_FLOOR))
        .build(ep.id())
        .context("starting mDNS")?;
    lookups.add(mdns.clone());
    Ok(mdns)
}

/// The local-network advertisement: `axihub/0;t=<type>;n=<name>`, at most 245 bytes (the name
/// is cut at a character boundary).
pub fn advert(device_type: DeviceType, name: &str) -> UserData {
    let mut s = format!("axihub/0;t={};n={}", device_type.as_str(), name);
    while s.len() > UserData::MAX_LENGTH {
        s.pop();
    }
    s.parse().expect("length checked")
}

/// Parses `axihub/0;t=<type>;n=<name>` into (name, type). Missing parts become `None`.
pub fn parse_advert(ud: &str) -> (Option<String>, Option<DeviceType>) {
    let mut name = None;
    let mut device_type = None;
    if let Some(rest) = ud.strip_prefix("axihub/0;") {
        for part in rest.splitn(2, ';') {
            if let Some(t) = part.strip_prefix("t=") {
                device_type = Some(DeviceType::parse_lenient(t));
            } else if let Some(n) = part.strip_prefix("n=") {
                name = Some(n.to_string());
            }
        }
    }
    (name, device_type)
}

/// Decodes the mDNS instance name iroh-mdns-address-lookup uses: the 32-byte public key in
/// lowercase base32 without padding (52 characters). Android's NsdManager reports this as the
/// service name. A 64-character hex ID is accepted too.
pub fn id_from_instance_name(name: &str) -> Option<EndpointId> {
    let name = name.trim();
    if name.len() == 64 {
        return name.parse().ok();
    }
    let upper = name.to_ascii_uppercase();
    let bytes = data_encoding::BASE32_NOPAD.decode(upper.as_bytes()).ok()?;
    let arr: [u8; 32] = bytes.try_into().ok()?;
    EndpointId::from_bytes(&arr).ok()
}

pub fn dial_addr(id: EndpointId, addrs: &[SocketAddr]) -> iroh::EndpointAddr {
    iroh::EndpointAddr::from_parts(id, addrs.iter().map(|a| TransportAddr::Ip(*a)))
}

/// The selected path of a connection: kind, remote address and QUIC RTT in milliseconds.
pub fn selected_path(conn: &Connection) -> Option<(PathKind, String, f64)> {
    let paths = conn.paths();
    for p in paths.iter() {
        if p.is_selected() {
            let kind = if p.is_relay() { PathKind::Relay } else { PathKind::Direct };
            return Some((kind, format!("{:?}", p.remote_addr()), p.rtt().as_secs_f64() * 1000.0));
        }
    }
    None
}

/// The IP addresses of a connection's open paths (relay paths have none).
pub fn path_ips(conn: &Connection) -> Vec<IpAddr> {
    conn.paths()
        .iter()
        .filter_map(|p| match p.remote_addr() {
            TransportAddr::Ip(sa) => Some(sa.ip()),
            _ => None,
        })
        .collect()
}

pub fn describe_paths(conn: &Connection) -> String {
    let paths = conn.paths();
    if paths.is_empty() {
        return "no open paths".into();
    }
    paths
        .iter()
        .map(|p| {
            format!(
                "{}{} {:?} rtt={:?}",
                if p.is_selected() { "*" } else { " " },
                if p.is_relay() { "RELAY" } else { "DIRECT" },
                p.remote_addr(),
                p.rtt()
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

pub fn short(id: &EndpointId) -> String {
    id.fmt_short().to_string()
}

/// Wraps an address lookup so what it publishes never includes user data (the device name).
#[derive(Debug)]
struct StripUserData<T>(T);

impl<T: AddressLookup> AddressLookup for StripUserData<T> {
    fn publish(&self, data: &EndpointData) {
        let mut data = data.clone();
        data.set_user_data(None);
        self.0.publish(&data);
    }

    fn resolve(&self, id: EndpointId) -> Option<BoxStream<Result<Item, LookupError>>> {
        self.0.resolve(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advert_roundtrip_and_truncation() {
        let ud = advert(DeviceType::Phone, "Pixel phone");
        assert_eq!(ud.to_string(), "axihub/0;t=phone;n=Pixel phone");
        assert_eq!(parse_advert(ud.as_ref()), (Some("Pixel phone".into()), Some(DeviceType::Phone)));
        // A name with ';' and '=' survives (only the first ';' after the type splits).
        assert_eq!(parse_advert("axihub/0;t=desktop;n=a;b=c").0.as_deref(), Some("a;b=c"));
        // Long Arabic name: cut at a character boundary, within the limit.
        let long = "عمر".repeat(100);
        let ud = advert(DeviceType::Desktop, &long);
        assert!(ud.to_string().len() <= UserData::MAX_LENGTH);
        assert!(parse_advert(ud.as_ref()).0.unwrap().starts_with("عمر"));
        assert_eq!(parse_advert("something else"), (None, None));
        assert_eq!(parse_advert("axihub/0;t=?;n=x").1, Some(DeviceType::Desktop));
    }

    #[test]
    fn instance_names() {
        let id = SecretKey::generate().public();
        let b32 = data_encoding::BASE32_NOPAD.encode(id.as_bytes()).to_ascii_lowercase();
        assert_eq!(b32.len(), 52);
        assert_eq!(id_from_instance_name(&b32), Some(id));
        assert_eq!(id_from_instance_name(&id.to_string()), Some(id));
        assert_eq!(id_from_instance_name("not a key"), None);
    }
}
