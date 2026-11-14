//! `PairedDevice.addresses`: the IP addresses the core knows for a paired device, kept current
//! and reported in `paired_changed` without an event for every flicker of the address list.
//!
//! Two hubs in one process, local-network-only, private mDNS service name, told about each other
//! through `add_nearby_hint` as in the other integration tests.

mod common;

use std::{net::IpAddr, time::Duration};

use axihub_core::*;
use common::*;

fn paired_events(h: &TestHub) -> Vec<Vec<PairedDevice>> {
    h.matching(|e| match e {
        HubEvent::PairedChanged(l) => Some(l.clone()),
        _ => None,
    })
}

fn ips(d: &PairedDevice) -> Vec<IpAddr> {
    d.addresses.iter().map(|a| a.parse().unwrap_or_else(|_| panic!("not an IP address: {a}"))).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn paired_devices_carry_their_current_addresses() {
    let svc = service("addr");
    let a = TestHub::start(&temp_dir("addr-a"), "Addr A", &svc, false).await;
    let b = TestHub::start(&temp_dir("addr-b"), "Addr B", &svc, false).await;
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());

    // Online: the live connection's paths and what discovery lists. B's own advertised
    // addresses are among them, and every entry is a plain IP address (no port).
    let on_a = a.device(&idb).expect("B is paired");
    let listed = ips(&on_a);
    assert!(!listed.is_empty(), "an online device has addresses: {on_a:?}");
    println!("online addresses {listed:?}; B reports {:?}", b.hub.local_addrs());
    let b_local: Vec<IpAddr> = b.hub.local_addrs().iter().filter_map(|s| s.parse::<std::net::SocketAddr>().ok()).map(|s| s.ip()).collect();
    assert!(listed.iter().any(|ip| b_local.contains(ip)), "{listed:?} vs B's addresses {b_local:?}");
    let mut sorted = listed.clone();
    sorted.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    sorted.dedup();
    assert_eq!(listed, sorted, "IPv4 before IPv6, ascending, no duplicates");
    assert!(!ips(&b.device(&ida).unwrap()).is_empty());

    // The shell's copy (from the events) agrees with `list_paired` once things settle.
    tokio::time::sleep(Duration::from_secs(4)).await;
    let last = paired_events(&a).pop().expect("paired_changed was sent");
    let from_event = last.iter().find(|d| d.id == idb).unwrap();
    assert_eq!(from_event.addresses, a.device(&idb).unwrap().addresses);

    // A burst of address changes (twenty different addresses within two seconds) must not
    // produce twenty events: the first goes out at once, the rest as one event after the rate
    // limit (three seconds).
    tokio::time::sleep(Duration::from_secs(3)).await;
    a.clear_events();
    let me = b.hub.get_self();
    let ud = format!("axihub/0;t={};n={}", me.device_type.as_str(), me.name);
    for n in 0..20u16 {
        a.hub.add_nearby_hint(&idb, &ud, &[format!("10.77.0.{}:4000", n + 1)]).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let during = paired_events(&a).len();
    assert!(during >= 1, "the first change is reported at once");
    assert!(during <= 2, "{during} paired_changed events during a burst of twenty address changes");
    wait_for("the final address is reported", Duration::from_secs(10), || {
        paired_events(&a).last().and_then(|l| l.iter().find(|d| d.id == idb).cloned()).is_some_and(|d| d.addresses.contains(&"10.77.0.20".to_string()))
    })
    .await;
    let total = paired_events(&a).len();
    assert!(total <= 3, "{total} paired_changed events for the whole burst");
    let now = a.device(&idb).unwrap();
    assert!(now.addresses.contains(&"10.77.0.20".to_string()), "{:?}", now.addresses);
    assert!(!now.addresses.contains(&"10.77.0.19".to_string()), "a hint replaces the earlier one: {:?}", now.addresses);
    println!("{during} events during the burst, {total} in all; addresses now {:?}", now.addresses);

    a.print_log();
    a.hub.shutdown().await;
    b.hub.shutdown().await;
}
