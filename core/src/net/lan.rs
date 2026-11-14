//! Which local addresses are "the LAN".
//!
//! Used for two things:
//! - the IPv4 interfaces mDNS joins and sends on (the spike S2 fix: Windows otherwise picked the
//!   Hyper-V/WSL adapter), and
//! - the addresses the local mDNS advertisement lists (an `AddrFilter`): no virtual adapters, no
//!   public address learned from a relay, no tunnels, no loopback.
//!
//! How an interface is judged virtual (`is_virtual_interface`), from what the operating system
//! reports through `netdev`:
//! - flags: down, loopback, point-to-point without broadcast (TUN-style);
//! - type: loopback, tunnel or PPP;
//! - MAC prefix of a hypervisor (Hyper-V `00:15:5d`, VirtualBox `08:00:27`, VMware `00:50:56`,
//!   `00:0c:29`, `00:05:69`, `00:1c:14`, Parallels `00:1c:42`, Xen `00:16:3e`, QEMU `52:54:00`)
//!   or Docker's `02:42`;
//! - name, Windows friendly name or description containing a known virtual or VPN marker
//!   (`vEthernet`, `Hyper-V`, `WSL`, `VirtualBox`, `VMware`, `Docker`, `Tailscale`, `ZeroTier`,
//!   `WireGuard`, `OpenVPN`, `TAP-Windows`, `Loopback`, `Bluetooth`, `Teredo`, `ISATAP`), or a Unix
//!   interface name starting with `docker`, `br-`, `veth`, `virbr`, `vmnet`, `vboxnet`, `tun`,
//!   `tap`, `wg`, `utun`, `zt`, `tailscale`, `dummy`, `rmnet`, `ccmni`, `p2p`, `lo`.
//!
//! This is a heuristic. If it leaves no IPv4 address at all, the core falls back to every
//! private or link-local IPv4 address iroh reports (the spike's behaviour), so discovery never
//! silently stops.
//!
//! On Android the interface type is not used: `netdev` reads it from `/sys/class/net`, which
//! SELinux denies to apps, so it carries no information there, and a read that sometimes
//! succeeded would make the result flip between reads (and rebuild mDNS for nothing).
//!
//! Reading the interfaces costs a netlink dump plus, on Linux, sysfs reads per interface. The
//! core reads them only at start, on `network_changed()`, when the endpoint's own address list
//! changes, and when discovery is rebuilt; never on a timer.

use std::{
    borrow::Cow,
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::{Arc, RwLock},
};

use iroh::{TransportAddr, address_lookup::AddrFilter};

/// The device's LAN addresses at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LanSnapshot {
    /// IPv4 addresses mDNS joins and sends on. Sorted.
    pub ipv4: Vec<Ipv4Addr>,
    /// Every address (v4 and v6) that may appear in the local advertisement.
    pub allowed: BTreeSet<IpAddr>,
    /// Interfaces left out, for the log.
    pub skipped: Vec<String>,
    /// True when the heuristic found nothing and the fallback was used.
    pub fallback: bool,
}

impl LanSnapshot {
    /// Reads the interfaces now. `endpoint_ips` are the addresses iroh itself reports; they are
    /// the fallback when interface listing finds no usable IPv4 address.
    pub fn read(endpoint_ips: &[IpAddr]) -> Self {
        let mut snap = LanSnapshot::default();
        for iface in netdev::get_interfaces() {
            let mac = iface.mac_addr.map(|m| m.octets());
            // The interface type comes from sysfs on Android, which apps may not read.
            let typed = |kinds: &[netdev::interface::types::InterfaceType]| {
                !cfg!(target_os = "android") && kinds.contains(&iface.if_type)
            };
            use netdev::interface::types::InterfaceType as T;
            let info = InterfaceInfo {
                name: &iface.name,
                friendly_name: iface.friendly_name.as_deref(),
                description: iface.description.as_deref(),
                up: iface.is_up(),
                loopback: iface.is_loopback() || typed(&[T::Loopback]),
                tun: iface.is_tun() || typed(&[T::Tunnel, T::Ppp]),
                mac,
            };
            let label = iface.friendly_name.clone().unwrap_or_else(|| iface.name.clone());
            if let Some(why) = is_virtual_interface(&info) {
                if !iface.ipv4.is_empty() || !iface.ipv6.is_empty() {
                    snap.skipped.push(format!("{label} ({why})"));
                }
                continue;
            }
            for net in &iface.ipv4 {
                let ip = net.addr();
                if is_lan_ipv4(ip) {
                    snap.ipv4.push(ip);
                    snap.allowed.insert(IpAddr::V4(ip));
                }
            }
            for net in &iface.ipv6 {
                let ip = net.addr();
                if is_lan_ipv6(ip) {
                    snap.allowed.insert(IpAddr::V6(ip));
                }
            }
        }
        if snap.ipv4.is_empty() {
            snap.fallback = true;
            for ip in endpoint_ips {
                if let IpAddr::V4(v4) = ip
                    && is_lan_ipv4(*v4)
                {
                    snap.ipv4.push(*v4);
                    snap.allowed.insert(*ip);
                }
            }
        }
        snap.ipv4.sort();
        snap.ipv4.dedup();
        snap
    }

    /// An `AddrFilter` for this snapshot's `allowed` set (fixed).
    #[cfg(test)]
    pub fn addr_filter(&self) -> AddrFilter {
        addr_filter(Arc::new(RwLock::new(self.allowed.clone())))
    }
}

/// An `AddrFilter` for the mDNS advertisement: keeps relay URLs and the IP addresses in
/// `allowed` (read at every publish, so it can be updated in place), drops everything else
/// (public reflexive addresses, virtual adapters).
pub fn addr_filter(allowed: Arc<RwLock<BTreeSet<IpAddr>>>) -> AddrFilter {
    AddrFilter::new(move |addrs: &Vec<TransportAddr>| {
        let allowed = allowed.read().unwrap();
        Cow::Owned(
            addrs
                .iter()
                .filter(|a| match a {
                    TransportAddr::Ip(sa) => allowed.contains(&sa.ip()),
                    _ => true,
                })
                .cloned()
                .collect(),
        )
    })
}

/// What `is_virtual_interface` looks at.
#[derive(Debug, Clone, Default)]
pub struct InterfaceInfo<'a> {
    pub name: &'a str,
    pub friendly_name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub up: bool,
    pub loopback: bool,
    pub tun: bool,
    pub mac: Option<[u8; 6]>,
}

const VIRTUAL_MARKERS: &[&str] = &[
    "vethernet",
    "hyper-v",
    "wsl",
    "virtualbox",
    "vmware",
    "docker",
    "tailscale",
    "zerotier",
    "wireguard",
    "openvpn",
    "tap-windows",
    "loopback",
    "bluetooth",
    "teredo",
    "isatap",
];

const VIRTUAL_NAME_PREFIXES: &[&str] = &[
    "docker", "br-", "veth", "virbr", "vmnet", "vboxnet", "tun", "tap", "wg", "utun", "zt", "tailscale", "dummy", "rmnet",
    "ccmni", "p2p", "lo",
];

const VIRTUAL_MAC_PREFIXES: &[[u8; 3]] = &[
    [0x00, 0x15, 0x5d], // Hyper-V
    [0x08, 0x00, 0x27], // VirtualBox
    [0x00, 0x50, 0x56], // VMware
    [0x00, 0x0c, 0x29], // VMware
    [0x00, 0x05, 0x69], // VMware
    [0x00, 0x1c, 0x14], // VMware
    [0x00, 0x1c, 0x42], // Parallels
    [0x00, 0x16, 0x3e], // Xen
    [0x52, 0x54, 0x00], // QEMU/KVM
];

/// Returns why the interface is not part of the LAN, or `None` if it is.
pub fn is_virtual_interface(i: &InterfaceInfo) -> Option<&'static str> {
    if !i.up {
        return Some("down");
    }
    if i.loopback {
        return Some("loopback");
    }
    if i.tun {
        return Some("tunnel");
    }
    if let Some(mac) = i.mac {
        if VIRTUAL_MAC_PREFIXES.iter().any(|p| mac[..3] == p[..]) {
            return Some("hypervisor MAC");
        }
        if mac[0] == 0x02 && mac[1] == 0x42 {
            return Some("docker MAC");
        }
    }
    for text in [Some(i.name), i.friendly_name, i.description].into_iter().flatten() {
        let lower = text.to_ascii_lowercase();
        if VIRTUAL_MARKERS.iter().any(|m| lower.contains(m)) {
            return Some("virtual adapter name");
        }
    }
    let name = i.name.to_ascii_lowercase();
    if VIRTUAL_NAME_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return Some("virtual interface name");
    }
    None
}

/// Private (RFC 1918) or link-local IPv4.
pub fn is_lan_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback() && (ip.is_private() || ip.is_link_local())
}

/// IPv6 usable on the LAN: unique-local (fc00::/7) or global unicast. Link-local is left out
/// (it needs a scope id, which the advertisement cannot carry).
pub fn is_lan_ipv6(ip: Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    let unique_local = (seg0 & 0xfe00) == 0xfc00;
    let link_local = (seg0 & 0xffc0) == 0xfe80;
    !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast() && !link_local && (unique_local || (seg0 & 0xe000) == 0x2000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(name: &str) -> InterfaceInfo<'_> {
        InterfaceInfo { name, up: true, ..Default::default() }
    }

    #[test]
    fn real_adapters_pass() {
        assert_eq!(is_virtual_interface(&up("wlan0")), None);
        assert_eq!(is_virtual_interface(&up("eth0")), None);
        assert_eq!(is_virtual_interface(&up("enp3s0")), None);
        let win = InterfaceInfo {
            name: "{8D3A...}",
            friendly_name: Some("Ethernet"),
            description: Some("Realtek PCIe GbE Family Controller"),
            up: true,
            mac: Some([0x04, 0x7c, 0x16, 1, 2, 3]),
            ..Default::default()
        };
        assert_eq!(is_virtual_interface(&win), None);
        let wifi = InterfaceInfo { friendly_name: Some("Wi-Fi"), description: Some("Intel(R) Wi-Fi 6 AX201 160MHz"), ..win.clone() };
        assert_eq!(is_virtual_interface(&wifi), None);
    }

    #[test]
    fn virtual_adapters_are_skipped() {
        // The two adapters from the device session of 2026-11-13.
        let wsl = InterfaceInfo {
            name: "{GUID}",
            friendly_name: Some("vEthernet (WSL (Hyper-V firewall))"),
            description: Some("Hyper-V Virtual Ethernet Adapter #2"),
            up: true,
            mac: Some([0x00, 0x15, 0x5d, 0xaa, 0xbb, 0xcc]),
            ..Default::default()
        };
        assert!(is_virtual_interface(&wsl).is_some());
        let default_switch = InterfaceInfo { friendly_name: Some("vEthernet (Default Switch)"), mac: None, ..wsl.clone() };
        assert!(is_virtual_interface(&default_switch).is_some());
        for n in ["docker0", "br-1a2b", "veth12", "virbr0", "tun0", "wg0", "utun3", "dummy0", "rmnet_data0", "p2p0", "lo"] {
            assert!(is_virtual_interface(&up(n)).is_some(), "{n}");
        }
        assert_eq!(is_virtual_interface(&InterfaceInfo { up: false, ..up("eth0") }), Some("down"));
        assert_eq!(is_virtual_interface(&InterfaceInfo { tun: true, ..up("eth0") }), Some("tunnel"));
        assert!(is_virtual_interface(&InterfaceInfo { mac: Some([0x52, 0x54, 0, 1, 2, 3]), ..up("eth0") }).is_some());
    }

    #[test]
    fn address_classes() {
        assert!(is_lan_ipv4("10.0.0.2".parse().unwrap()));
        assert!(is_lan_ipv4("10.0.0.5".parse().unwrap()));
        assert!(is_lan_ipv4("169.254.3.4".parse().unwrap()));
        assert!(!is_lan_ipv4("203.0.113.45".parse().unwrap()));
        assert!(!is_lan_ipv4("127.0.0.1".parse().unwrap()));
        assert!(is_lan_ipv6("fd12::1".parse().unwrap()));
        assert!(is_lan_ipv6("2001:db8::1".parse().unwrap()));
        assert!(!is_lan_ipv6("fe80::1".parse().unwrap()));
        assert!(!is_lan_ipv6("::1".parse().unwrap()));
        assert!(!is_lan_ipv6("ff02::fb".parse().unwrap()));
    }

    #[test]
    fn filter_drops_public_and_virtual_addresses() {
        let snap = LanSnapshot {
            ipv4: vec!["10.0.0.2".parse().unwrap()],
            allowed: ["10.0.0.2".parse().unwrap()].into_iter().collect(),
            ..Default::default()
        };
        let addrs: Vec<TransportAddr> = vec![
            TransportAddr::Ip("10.0.0.2:47800".parse().unwrap()),
            TransportAddr::Ip("172.16.0.1:47800".parse().unwrap()),
            TransportAddr::Ip("203.0.113.45:47800".parse().unwrap()),
        ];
        let out = snap.addr_filter().apply(&addrs).into_owned();
        assert_eq!(out, vec![TransportAddr::Ip("10.0.0.2:47800".parse().unwrap())]);
    }

    /// Runs the real interface listing on this machine (no assertion on the result, which
    /// depends on the machine; it must not panic).
    #[test]
    fn reads_this_machine() {
        let snap = LanSnapshot::read(&[]);
        println!("LAN snapshot: {snap:?}");
    }
}
