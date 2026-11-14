# AxiHub patch to iroh-mdns-address-lookup 0.6.1

This folder is a copy of `iroh-mdns-address-lookup` 0.6.1 from crates.io with the additions below. The workspace uses it through `[patch.crates-io]` in the root `Cargo.toml`. Every change is marked `AxiHub patch` in `src/lib.rs`.

It depends on the vendored `swarm-discovery` (`../swarm-discovery`, see its `PATCH.md`) by path, so a project that patches this crate needs no second entry for that one.

## The changes

1. `MdnsAddressLookupBuilder::multicast_interfaces_v4(Vec<Ipv4Addr>)`, passed through to swarm-discovery's existing `Discoverer::with_multicast_interfaces_v4`. With a non-empty list, swarm-discovery joins 224.0.0.251 on each listed interface and sends from a socket bound to each interface address (with `IP_MULTICAST_IF`). An empty list keeps the 0.6.1 behaviour: one join on `INADDR_ANY` and sends through the operating system's default multicast interface.
2. `MdnsAddressLookupBuilder::announce_floor(Option<Duration>)`: swarm-discovery's announcement floor (`with_max_quiet`). `None` keeps the 0.6.1 behaviour.
3. `MdnsAddressLookup::stats()` returns the discoverer's counters (`MdnsStats`, swarm-discovery's `StatsSnapshot`); `set_muted(bool)` is a test hook.
4. `MdnsAddressLookup::republish()` applies the address filter to the last published data again, for a filter whose answer changed (the core's filter reads a shared set of allowed addresses, so a change of the advertised addresses does not need a new instance).
5. `MdnsAddressLookupBuilder::min_peer_expiry(Option<Duration>)`: swarm-discovery's peer expiry floor (`with_min_expiry`, see its `PATCH.md`): a peer is reported as `DiscoveryEvent::Expired` only after this much silence. `None` keeps the 0.6.1 behaviour. `MdnsAddressLookup::set_receive_loss(percent)` is a test hook that drops received answers.

## Why

1. On the Windows test PC the default multicast interface was the Hyper-V/WSL virtual adapter, so mDNS never reached the LAN: the PC could not see the phone or tablet, and they could not see it. Found and fixed in the device session of 2026-11-13 (spike S2, an early experiment that is not part of the public repository). The core passes the device's real LAN IPv4 addresses (see `core/src/net/lan.rs`).
2. to 4. (and 5., the peer expiry floor, added with core 0.4.0 after the nearby list was seen flapping on Wi-Fi) Added after the tablet's discovery went silent on 2026-11-13: the core watches the counters, rebuilds discovery when it stops sending, and logs a summary (`core/src/discovery.rs`).

## Upstream

Change 1 is small, general and backwards compatible, so it should be offered upstream to <https://github.com/n0-computer/iroh-address-lookups> as a pull request; so could 3 and 4. Once a release contains what the core needs, delete this folder (and `vendor/swarm-discovery` with it) and the `[patch.crates-io]` entry.

## Projects outside this workspace

`[patch.crates-io]` only applies to the workspace that declares it. A separate Cargo project that depends on `core/` by path (for example `desktop/src-tauri`) must add the same entry to its own manifest, or the build fails on the missing builder method:

```toml
[patch.crates-io]
iroh-mdns-address-lookup = { path = "../../vendor/iroh-mdns-address-lookup" }
```

(The path is relative to that project's `Cargo.toml`.) The vendored swarm-discovery comes with it; no second entry is needed.
