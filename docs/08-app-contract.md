# 08 App contract (phase 1)

The interface between the shared core and the app shells (the desktop UI and the Android UI). It exists so the core and the shells can be built at the same time. The core implements it; each shell calls it. When the core's real API differs for a good reason, this file is updated to match and the shells follow.

Scope: phase 1 of [06 Roadmap](06-roadmap.md) only. Identity, discovery, pairing, the device list, device status, per-device capability switches, settings and logs. Clipboard, notifications, files and the rest add their own sections when they are built.

All values are plain data that serialises to JSON. Field names are `snake_case`. Times are Unix milliseconds.

**Implementation:** `core/` (crate `axihub-core`). The types below are `core/src/types.rs`, used unchanged by the async Rust API (`Hub`, desktop) and the UniFFI API (`AxiHub`, Android). How to embed it, threading, and the exact Rust and Kotlin signatures: [core/README.md](../core/README.md). Updated 2026-11-13 to match the core as built; 2026-11-14 for core 0.4.0 (`PairedDevice.addresses`, a steadier nearby list).

## Types

```ts
type DeviceId = string;            // 64 lowercase hex characters (the public key)
type DeviceType = "phone" | "tablet" | "desktop" | "laptop";
type Platform = "android" | "windows" | "linux";
type ConnectionState = "offline" | "connecting" | "online";
type PathKind = "direct" | "relay";

interface SelfInfo {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
  platform: Platform;
  app_version: string;
  status: DeviceStatus | null;     // this device's own status, null until first read
  capabilities: Capability[];      // what this device offers
}

interface DeviceStatus {
  battery_percent: number | null;  // null when the device has no battery
  charging: boolean | null;        // on external power; null when unknown or no battery
  network: "wifi" | "ethernet" | "cellular" | "none" | null;
  updated_at: number;
}

interface Capability {
  id: string;                      // e.g. "status", "clipboard"
  roles: ("source" | "sink")[];
  version: number;
}

interface PairedDevice {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
  platform: Platform | null;       // known after the first hello
  paired_at: number;
  state: ConnectionState;
  path: PathKind | null;           // null unless online
  rtt_ms: number | null;           // QUIC's round-trip estimate on the path; null unless online
  last_seen: number | null;        // now while online
  status: DeviceStatus | null;     // last received; kept while offline
  capabilities: Capability[];      // what the other device offers (from its last hello, kept while offline)
  disabled_capabilities: string[]; // switched off by me for this device
  addresses: string[];             // IP addresses the core currently knows for it (no ports), see below
}

interface NearbyDevice {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
  platform: Platform | null;       // known only for paired devices; the LAN advertisement does not carry it
  paired: boolean;
}

type PairingStage =
  | "connecting"
  | "awaiting_confirmation"        // the user must accept or decline (with a code, or for an incoming token request without one)
  | "waiting_for_peer"             // I accepted (or sent my token); the other side has not yet
  | "paired"
  | "declined"
  | "failed"
  | "expired"
  | "cancelled";                   // stopped on this device with cancel_pairing

interface PairingSession {
  session_id: string;
  peer: { id: DeviceId; name: string; device_type: DeviceType };
  direction: "outgoing" | "incoming";
  method: "code" | "token";
  stage: PairingStage;
  code: string | null;             // six digits, shown as "123 456"; code method only
  error: string | null;            // why it failed or expired; "declined on the other device" / "cancelled on the other device"
  expires_at: number;              // when it ends as "expired" if unfinished (90 s after it began)
}

interface PairingOffer {
  token: string;                   // what a QR code carries: "axihub0:<id hex>:<secret>:<expiry>:<name>"
  expires_at: number;
}

interface PingResult {
  rtt_ms: number;                  // hub.ping to hub.pong
  path: PathKind;
}

interface Settings {
  device_name: string;
  start_at_login: boolean;         // stored by the core; the desktop shell acts on it
  local_network_only: boolean;     // no relays, no internet lookup
}

interface LogEntry {
  time: number;
  level: "debug" | "info" | "warn" | "error";
  message: string;
}

interface CoreError {              // every failed command
  kind: "invalid_argument" | "not_found" | "unreachable" | "storage" | "stopped" | "failed";
  message: string;                 // human-readable
}
```

In Kotlin the enums are enum classes (`NetworkKind.NO_NETWORK` is `"none"`), the events a sealed class, and errors `CoreException` subclasses.

## Commands

Each returns a result or a `CoreError`.

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `get_self` | — | `SelfInfo` | |
| `list_paired` | — | `PairedDevice[]` | Sorted by name |
| `list_nearby` | — | `NearbyDevice[]` | Devices on the local network, paired or not. A paired device on the LAN is listed with `paired: true` |
| `set_pairing_open` | `open: boolean` | — | Incoming confirmation-code requests are considered only while this is true. The shell sets it while its pairing screen is visible. Token requests are governed by the offer instead |
| `get_pairing_open` | — | `boolean` | The current flag (false at start), for a UI that reloads |
| `pair_with_nearby` | `device_id` | `PairingSession` | Starts pairing by confirmation code. Returns at once in stage `connecting`. `not_found` if the device is not in `list_nearby` |
| `create_pairing_offer` | — | `PairingOffer` | For display as a QR code or text. Valid for two minutes, single use; replaces any earlier offer. While it exists, incoming token requests are considered |
| `cancel_pairing_offer` | — | — | |
| `accept_pairing_token` | `token: string` | `PairingSession` | Scanned or pasted from another device's offer. All whitespace is removed before parsing (a pasted token may be wrapped). A malformed or expired token is an `invalid_argument` error and starts no session |
| `confirm_pairing` | `session_id, accept: boolean` | — | The user's answer, only in stage `awaiting_confirmation` |
| `cancel_pairing` | `session_id` | — | Stops a running session of either direction; it ends as `cancelled`. `not_found` if it already ended |
| `list_pairing_sessions` | — | `PairingSession[]` | Sessions that have not ended, oldest first, for a UI that reloads |
| `unpair` | `device_id` | — | Also tells the other device: at once if connected, otherwise by one attempt in the background; failing that, the other device finds out the next time it connects |
| `set_capability_enabled` | `device_id, capability_id, enabled: boolean` | — | Saved. Switching `status` off stops sending and receiving it and clears the stored value |
| `ping` | `device_id` | `PingResult` | Connects first if needed (can take up to about 30 s) |
| `get_settings` | — | `Settings` | |
| `update_settings` | `patch: Partial<Settings>` | `Settings` | Changing `device_name` updates what other devices see (LAN advertisement and connected devices). Changing `local_network_only` restarts networking: connections drop and come back within seconds |
| `export_logs` | — | `string` | Path of the written log file (`<data dir>/logs/`) |
| `recent_logs` | `max: number` | `LogEntry[]` | The buffered log (up to 5000 entries), oldest first; `max` 0 means all. For a log view opened after start |

Platform commands, called by the shells rather than by the UI:

| Command | Arguments | Notes |
|---|---|---|
| `network_changed` | — | Android: on every change of the default network. iroh cannot see network changes from native code there |
| `add_nearby_hint` | `instance, user_data, addrs: string[]` | Android: a device found by NsdManager (`_axihub0._udp`) |
| `status_changed` | — | Battery, charging or network may have changed; the core reads its status provider now |
| `restart_discovery` | — | Rebuilds local discovery (mDNS) from scratch and reconnects paired devices. For a "restart discovery" action in the shell's settings; the core also rebuilds discovery by itself when it finds that it stopped sending |

Start-up (`HubConfig`, plus the platform's key store and status provider) and shutdown are described in [core/README.md](../core/README.md).

## Events

The core pushes these to the shell. Each carries the full current value, so a shell can simply replace what it holds. As JSON: `{"event": "<name>", "payload": <payload>}`.

| Event | Payload | When |
|---|---|---|
| `paired_changed` | `PairedDevice[]` | Any change to the paired list or to a paired device's state, path, status, capabilities, name, switches or addresses. Not for `rtt_ms` or `last_seen` alone. A change of `addresses` alone is sent at most once every 3 s |
| `nearby_changed` | `NearbyDevice[]` | A device appears, disappears (10 to 16 s after it stops answering), changes name or type, or is paired or unpaired. Not sent when the list is the one last sent, and a device that keeps announcing never disappears and reappears |
| `pairing_changed` | `PairingSession` | Every stage change of a pairing session, including new incoming requests |
| `self_changed` | `SelfInfo` | The device name or this device's own status changes |
| `log` | `LogEntry` | A log line, for the in-app log view |

On Android the events arrive in batches through one callback; within a batch only the last `paired_changed`, `nearby_changed` and `self_changed` are kept, and the first batch after start carries the current state.

`PairedDevice.addresses` (core 0.4.0): the IP addresses, without ports, that the core knows for the device right now: those of the live connection's paths (relay paths have none) and those local discovery lists for it (its latest mDNS announcement while mDNS still sees it, and what `add_nearby_hint` last gave). IPv4 before IPv6, each ascending, no duplicates; empty when unknown (offline and not on the local network). A shell can match an adb device to a paired device by comparing them with the device's addresses instead of parsing the log.

## Pairing as the user sees it

| Method | This device | Stages |
|---|---|---|
| Code | starts it (`pair_with_nearby`) | `connecting` → `awaiting_confirmation` with the code → `waiting_for_peer` → `paired` |
| Code | is asked | appears as `connecting`, then `awaiting_confirmation` with the code → `waiting_for_peer` → `paired` |
| Token | scanned or pasted the token (`accept_pairing_token`) | `connecting` → `waiting_for_peer` → `paired`; `code` stays null and this user is not asked |
| Token | showed the offer | appears directly as `awaiting_confirmation` with `code: null`: "'X' used this device's pairing code. Pair with it?" → `paired`. This side must answer with `confirm_pairing` |

- Any session can end as `declined` (`error` null if this user said no, "declined on the other device" otherwise), `failed` (`error` says why, for example that the other device's pairing screen is closed), `expired` (unfinished at `expires_at`) or `cancelled` (this device called `cancel_pairing`).
- When the other device cancels: a session this device was asked about ends `failed`; a session this device started ends `declined` with "cancelled on the other device".
- An incoming request that is refused (pairing closed, no offer, a wrong token, more than one request per 3 seconds from the same device, three requests already waiting) creates no session and does not reach the user.

## Behaviour the shells can rely on

- Paired devices are connected automatically whenever they are reachable, and reconnected after sleep, restart and network change. The shell never has to ask for a connection; `state` reflects it. `connecting` is shown while a connection attempt runs after something suggests the device is back (start, seen on the LAN, network change, just paired, connection lost); quiet background retries of an absent device leave it `offline`.
- An incoming pairing request while pairing is closed is refused without bothering the user.
- A pairing session that nobody answers ends as `expired` after 90 seconds (`expires_at`).
- On Android, an incoming pairing request while the app is not on screen must reach the user as a notification. This was missing in the test app and made a pairing time out during the device session of 2026-11-13.
- A connected device that disappears without closing the connection (killed, out of range, network gone) is shown `offline` about 10 seconds later. Detecting this adds no traffic while the device is reachable.
- The core keeps this device discoverable on the local network by itself: it checks that its discovery is still sending and rebuilds it if not, logging why. The log carries a one-line discovery summary every few minutes.
- The `status` capability is the only one in phase 1. Each device reports its own `DeviceStatus` to each paired device when it changes, at most once every 30 seconds per device, and once right after each connection is made. It is exchanged only with devices whose hello offers it and only while it is switched on for that device.
- A device that unpaired this device while they were apart is removed from `list_paired` the next time they connect.
