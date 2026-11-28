# axihub-core

The shared core of AxiHub. Phase 1: identity, local discovery, pairing, the connection manager, the hello and capability exchange, the `status` capability, settings and logs ([docs/08-app-contract.md](../docs/08-app-contract.md)). Phase 2 (core 0.3.0): the capability framework, clipboard, notifications with history, files and links, and ring ([docs/09-phase2-contract.md](../docs/09-phase2-contract.md); see [Phase 2](#phase-2) below). Core 0.4.0 (2026-11-14) is a batch of requests from the shells: a paired device's addresses, a stable nearby list, one `transfer_changed` per real change, a `transfers_cleared` event, Kotlin defaults on the patch records and a per-item callback for outgoing transfers; see [Changes in 0.4.0](#changes-in-040). Core 0.6.0 (2026-11-28) adds phase 3 ([docs/10-phase3-contract.md](../docs/10-phase3-contract.md)): SMS with history, calls, media, and the gaps the desktop rebuild found (device model, Wi-Fi name, network health, the clipboard per device, a source's notification apps from afar, the activity record); see [Phase 3](#phase-3). Storage and the screen without debugging (also phase 3) are not built yet.

One implementation, two front doors, one set of types:

| Front door | For | Style |
|---|---|---|
| `axihub_core::Hub` | Desktop shell (Tauri), `axihub-cli`, tests | async Rust, events on a `tokio::sync::broadcast` channel |
| `axihub_core::AxiHub` (UniFFI) | Android (Kotlin), later Swift | blocking calls, events through a callback interface |

The contract's types live in `src/types.rs` and nowhere else. They derive serde (JSON exactly as in the contract: `snake_case` fields, enums as `snake_case` strings) and the UniFFI derives, so the Rust API, the JSON a desktop shell hands its UI, and the Kotlin classes cannot drift.

## Building

```powershell
cargo build                      # workspace: core + cli
cargo test --workspace           # unit tests and the integration tests (about 2.5 min)
cargo ndk -t arm64-v8a --platform 29 check -p axihub-core   # Android type check
```

- The history store is SQLite compiled from source (`rusqlite` with `bundled`): every target needs only its C compiler, which iroh needs anyway. Checked: Windows (MSVC) build and tests, and `cargo ndk -t arm64-v8a --platform 29 check` (which compiles the C with the NDK). Linux not built here.
- The workspace patches `iroh-mdns-address-lookup` (see `vendor/iroh-mdns-address-lookup/PATCH.md`), which in turn uses a vendored `swarm-discovery` by path (`vendor/swarm-discovery/PATCH.md`). A Cargo project outside this workspace that depends on `core/` by path, such as `desktop/src-tauri`, must repeat that one `[patch.crates-io]` entry or it will not compile; the swarm-discovery copy comes with it.
- Android library builds: use `--profile android` (defined in the root `Cargo.toml`; `panic = "unwind"` is required) and link with `-C link-arg=-Wl,-z,max-page-size=16384` for 16 KB-page devices, as spike S2 did through its `.cargo/config.toml` (not part of this workspace; set `CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS` in the Android build script). NDK r28 already defaults to 16 KB pages.
- Kotlin bindings are generated from the host build of the library: `uniffi-bindgen generate target/debug/axihub_core.dll --language kotlin --out-dir <dir>` (UniFFI 0.32.2, library mode; `core/uniffi.toml` is picked up automatically and sets the package `dev.axihub.core`; do not pass it with `--config`). Checked on 2026-11-14 with core 0.4.0 (using the bindgen binary the Android project builds): generation succeeds; the Kotlin was not compiled. Compared with the Kotlin checked in under `android/` (generated from 0.3.0), the differences are exactly: `PairedDevice.addresses` (default `listOf()`), `HubEvent.TransfersCleared` and the record `TransfersCleared`, defaults (`= null`) on every field of the four patch records, the interface `TransferItemObserver` and the extra `observer: TransferItemObserver? = null` parameter of `AxiHub.sendStreams`.

## Starting the core

```rust
use axihub_core::*;

let mut config = HubConfig::new(data_dir, DeviceType::Desktop);
config.app_version = "0.1.0".into();
let hub = Hub::start(config, StartOptions::default()).await?;   // inside a tokio runtime
let mut events = hub.subscribe();
```

`HubConfig` (also a UniFFI record):

| Field | Meaning |
|---|---|
| `data_dir` | Folder for the key, paired list, settings and exported logs. Created if missing |
| `device_type` | `phone`, `tablet`, `desktop`, `laptop`. The shell decides |
| `default_device_name` | Used on first run only. Empty: the name from an imported spike directory, else the host name the operating system reports (Windows: the DNS host name; elsewhere `gethostname`; then `COMPUTERNAME`/`HOSTNAME` and `/etc/hostname`; "localhost" does not count), else "AxiHub device" |
| `app_version` | The shell's version, sent in the hello and shown in `SelfInfo`. Empty: the core's version |
| `port` | Fixed UDP port. 0: reuse the port of the last run if free, otherwise random. Reusing it keeps peers' cached addresses valid |
| `log_level` | Lowest level kept in the log and sent as `log` events |
| `iroh_log_filter` | `tracing` filter for iroh's own messages; empty means `warn`. Installed once per process, only if no subscriber exists |

`StartOptions` (Rust only; the UniFFI constructor takes the first two as arguments):

| Field | Default |
|---|---|
| `secret_store: Option<Arc<dyn SecretStore>>` | `DpapiSecretStore` on Windows, `PlainFileSecretStore` (insecure) elsewhere |
| `status_provider: Option<Arc<dyn StatusProvider>>` | `SystemStatusProvider` |
| `settings: Option<SettingsPatch>` | Settings applied and saved before the network starts (the CLI's `--local-only`) |
| `mdns_service: Option<String>` | `axihub0`. Tests use another name so real devices never see them |
| `self_check: Option<SelfCheck>` | Discovery self-check timing: check every 10 s, rebuild after 45 s without sending. Tests shorten it |

Phase 2 added two `HubConfig` fields, both with defaults, so `HubConfig::new` callers and Kotlin constructor calls compile unchanged: `notification_source` (default false; true on Android: announce the `notifications` source role and allow `notification_posted`) and `default_receive_dir` (the platform's default folder for received files; empty: `XDG_DOWNLOAD_DIR/AxiHub` when set, else `USERPROFILE`/`HOME` + `Downloads/AxiHub`; `<data_dir>/received` on Android).

Phase 3 (0.6.0) added four more, with defaults: `sms_source`, `calls_source`, `media_source` (announce that source role and allow its commands) and `model` (sent in the hello; empty: unknown, cut to 128 characters).

`start` returns once the endpoint is bound. It never waits for the internet and never calls `Endpoint::online()`.

## Commands

All commands of the contract, with the same names. Errors are `CoreError` (below).

| Contract command | `Hub` (async Rust) | `AxiHub` (UniFFI, blocking) | Notes |
|---|---|---|---|
| `get_self` | `get_self() -> SelfInfo` | same | |
| `list_paired` | `list_paired() -> Vec<PairedDevice>` | same | Sorted by name |
| `list_nearby` | `list_nearby() -> Vec<NearbyDevice>` | same | Sorted by name |
| `set_pairing_open` | `set_pairing_open(bool)` | same | Gates confirmation-code requests. Token requests are gated by the offer instead |
| `pair_with_nearby` | `async pair_with_nearby(&str) -> Result<PairingSession>` | same | Returns at once in stage `connecting`. `NotFound` if the device is not in `list_nearby` |
| `create_pairing_offer` | `create_pairing_offer() -> Result<PairingOffer>` | same | Two minutes, single use, replaces an older offer |
| `cancel_pairing_offer` | `cancel_pairing_offer()` | same | |
| `accept_pairing_token` | `async accept_pairing_token(&str) -> Result<PairingSession>` | same | Returns at once. A malformed or expired token is an `InvalidArgument` error, with no session |
| `confirm_pairing` | `confirm_pairing(&str, bool) -> Result<()>` | same | Only for a session in `awaiting_confirmation` |
| `cancel_pairing` | `cancel_pairing(&str) -> Result<()>` | same | Ends a running session as `cancelled` (either direction) |
| `list_pairing_sessions` | `list_pairing_sessions() -> Vec<PairingSession>` | same | Unfinished sessions, oldest first |
| `get_pairing_open` | `get_pairing_open() -> bool` | same | |
| `unpair` | `async unpair(&str) -> Result<()>` | same | Sends `pair.revoke` now if connected, otherwise tries one dial for 10 s in the background |
| `set_capability_enabled` | `set_capability_enabled(&str, &str, bool) -> Result<()>` | same | Persisted; enforced both ways |
| `ping` | `async ping(&str) -> Result<PingResult>` | same | Dials first if needed (up to about 30 s); redials once if a reused session is dead |
| `get_settings` | `get_settings() -> Settings` | same | |
| `update_settings` | `async update_settings(SettingsPatch) -> Result<Settings>` | same | See Settings |
| `export_logs` | `export_logs() -> Result<String>` | same | Writes `<data_dir>/logs/axihub-<UTC time>.log`, returns the path |
| `recent_logs` | `recent_logs(usize) -> Vec<LogEntry>` | `recent_logs(u32)` | The buffered log, oldest first; 0 means all (up to 5000) |

Platform commands (not in the contract's table, added for the shells):

| `Hub` | `AxiHub` | Use |
|---|---|---|
| `subscribe()` | `HubListener` passed to `start` | Events |
| `async network_changed()` | `network_changed()` | **Android: call on every default-network change.** iroh cannot see network changes from native code there. Re-reads the LAN interfaces and rebuilds mDNS only if the IPv4 interfaces changed (a change of advertised addresses alone updates the advertisement in place), pings live sessions (dropping dead ones) and redials offline devices at once |
| `async restart_discovery()` | `restart_discovery()` | Rebuilds mDNS from scratch and redials paired devices. For a "restart discovery" action in the settings; the core's self-check does the same by itself |
| `discovery_status()` | | The current mDNS instance (number, why it was built, interfaces) and its counters (`MdnsStats`). Diagnostics and tests; the log carries the same as a summary line |
| `add_nearby_hint(instance, user_data, addrs)` | same | **Android: feed NsdManager results** for `_axihub0._udp`: the service name (52-character base32 key, or a hex ID), the TXT attribute `user-data`, and resolved `ip:port` strings |
| `status_changed()` | same | Battery, charging or network may have changed: read the `StatusProvider` now |
| `local_addrs()` | same | The endpoint's addresses, for diagnostics |
| `async shutdown()` | `stop()` | Graceful close of every connection, then the endpoint. Safe to call twice |
| `is_running()`, `data_dir()` | `is_running()` | |
| | `core_version()` (free function) | |

## Events

`HubEvent`, as in the contract. Each carries the full current value; a shell can replace what it holds.

| Event | Payload | When |
|---|---|---|
| `paired_changed` | `Vec<PairedDevice>` | Pairing, unpairing, state (`offline`/`connecting`/`online`), path kind, status, capabilities, name, switches or addresses change. Not for RTT or `last_seen` alone. A change of `addresses` alone is sent at most once every 3 s |
| `nearby_changed` | `Vec<NearbyDevice>` | A device appears, disappears (10 to 16 s after its last mDNS answer), changes name or type, or becomes paired or unpaired. Never sent when the list is the one last sent |
| `pairing_changed` | `PairingSession` | Every stage change, including new incoming requests |
| `self_changed` | `SelfInfo` | The device name or this device's own status (`SelfInfo.status`) changes |
| `log` | `LogEntry {time, level, message}` | A log line at or above `HubConfig.log_level` |

JSON form (serde), for a desktop shell passing events to its UI: `{"event": "paired_changed", "payload": [ ... ]}`.

Rust: `hub.subscribe()` returns a `broadcast::Receiver<HubEvent>` (capacity 512). On `RecvError::Lagged`, refresh with `list_paired`, `list_nearby` and `get_self`. Subscribe right after `start`; anything logged during start is in `recent_logs`.

UniFFI: `HubListener.on_events(events: List<HubEvent>)` is called from one dedicated thread, never concurrently, with everything queued since the last call. Within a batch only the last `PairedChanged`, `NearbyChanged` and `SelfChanged` are kept; `PairingChanged` and `Log` events all arrive, in order. The first call after start carries the current self, paired and nearby state. A lagging listener gets fresh full state instead of the lost events. A throwing listener does not stop delivery. The listener should hand work to the UI thread and return.

### Pairing stages

| Method, direction | Stages |
|---|---|
| Code, outgoing | `connecting` → `awaiting_confirmation` (code set) → `waiting_for_peer` → `paired` |
| Code, incoming | `connecting` → `awaiting_confirmation` (code set) → `waiting_for_peer` → `paired` |
| Token, outgoing (scanned or pasted the token) | `connecting` → `waiting_for_peer` → `paired`, `code` null |
| Token, incoming (showed the offer) | `awaiting_confirmation` (code `null`: "X used this device's pairing code. Pair?") → `paired` |

Any session can end in `declined` (this user said no: `error` null; the other side said no: `error` "declined on the other device"; the other side cancelled a session this device started: "cancelled on the other device"), `failed` (`error` says why, for example the other device's pairing screen is closed; also when the device that started a session cancels it), `expired` (unfinished at `expires_at`, 90 s after the start) or `cancelled` (`cancel_pairing` on this device). A cancelled flow is dropped; its connection closes with code 2, and a cancelled incoming session first sends `pair.reject` "cancelled by user". An incoming request that is refused (pairing closed, no offer, rate limited, too many open, wrong token proof) creates no session and is only logged.

## Errors

`CoreError`: `InvalidArgument`, `NotFound`, `Unreachable`, `Storage`, `Stopped`, `Failed`, each with a human-readable message. Kotlin sees `CoreException` subclasses whose `message` is that text. `serde` serialises it as `{"kind": "not_found", "message": "..."}` for a desktop UI.

`CoreError` is a flat UniFFI error so that `message` stays the plain text in Kotlin; a flat error cannot carry its message from Kotlin back into Rust, though. The `SecretStore` trait therefore has its own error, `SecretStoreError` (`Unavailable`, `KeyLost`, `Failed`, each with a `reason`), which crosses in both directions: a Kotlin store throws `SecretStoreException.KeyLost("...")` and the core logs and returns `CoreError::Storage` with that reason. Any other exception from a Kotlin store becomes `Failed` with the exception's text.

## Threading

- `Hub::start` must run inside a multi-threaded tokio runtime; the hub spawns its tasks there (connection manager, status poller, mDNS, accept loop, one reader per session). `Hub` is `Clone + Send + Sync`; clones control the same hub. Every method may be called from any task or thread; the non-async ones never block on the network. A Tauri app can keep one `Hub` in its state and call it from commands.
- `AxiHub` (UniFFI) owns its own tokio runtime (2 worker threads). Its methods block the calling thread: call them from `Dispatchers.IO`, never from the main thread. `ping` can block for up to about 30 s; the pairing calls return at once.
- Platform callbacks (`SecretStore`, `StatusProvider`) are called from background threads: `SecretStore` once at start, `StatusProvider` every 15 s and after `status_changed()`, on a blocking-pool thread.
- Internal locks are `std::sync::Mutex`es held only for short, non-async sections.

## Embedding

### Desktop shell (Tauri)

1. Depend on `axihub-core` by path and add the `[patch.crates-io]` entry from `vendor/iroh-mdns-address-lookup/PATCH.md` to the Tauri crate's manifest.
2. In `setup`, inside Tauri's async runtime: `Hub::start(config, StartOptions::default())`. The data directory should be the app's data folder, for example `%APPDATA%\AxiHub` on Windows and `~/.local/share/axihub` on Linux. On Windows the default secret store is DPAPI. On Linux it is the plain-file fallback until a Secret Service or KWallet `SecretStore` is written in the shell.
3. Spawn a task that reads `hub.subscribe()` and forwards each `HubEvent` to the window (`emit("hub-event", &event)`); the serde form is the contract's JSON.
4. Map each Tauri command to the `Hub` method of the same name; `CoreError` serialises for the UI.
5. Call `hub.shutdown().await` before the process exits, so the other devices see a clean close instead of waiting for a timeout.
5a. Optionally offer `restart_discovery()` in the settings (see Android step 8).
6. `start_at_login` is only stored by the core; the shell registers or removes the autostart entry.
7. Windows Firewall asks once per executable path when the app first listens. The installed app's path should be fixed (MSIX); during development each new build folder prompts again.

### Android

1. Before anything else: `System.loadLibrary("axihub_core")` and `NativeInit.installContext(applicationContext)`, where `NativeInit` is a Kotlin object in package **`dev.axihub.core`** with `@JvmStatic external fun installContext(context: Context)`. Without it, iroh falls back to public DNS servers (spike S2, finding 2).
2. In the foreground service (type `connectedDevice`, holding a `WifiManager.MulticastLock`): `AxiHub.start(config, listener, secretStore, statusProvider)`. Pass a Keystore-backed `SecretStore`: with `null` the key is stored unencrypted (`secret_key.hex`).
3. Implement `StatusProvider` with BatteryManager and ConnectivityManager; call `statusChanged()` from the battery and network callbacks.
4. Register a default-network callback (debounced, about 1 s) that calls `networkChanged()`.
5. Browse `_axihub0._udp` with NsdManager and pass results to `addNearbyHint`.
6. Show a notification for every `PairingChanged` with direction `Incoming` and stage `AwaitingConfirmation` while the app is not on screen (contract requirement; the test app lacked it on 2026-11-13). Call `setPairingOpen(true)` only while the pairing screen is visible.
7. Call `stop()` when the service is destroyed.
8. Offer `restartDiscovery()` (and a restart of the hub) in the settings, as the user's remedy when other devices stop listing this one. Restart the platform's own NsdManager browse at the same time.

## Phase 2

### Commands

Same names as [09](../docs/09-phase2-contract.md). `Hub` methods are sync unless marked async; `AxiHub` (UniFFI) has the same methods, all blocking, with `String`/`Option<String>` arguments.

| Contract command | `Hub` (Rust) | Notes |
|---|---|---|
| `clipboard_local_changed` | `clipboard_local_changed(Option<ClipboardContent>, bool) -> Result<()>` | Returns at once; may be called from any thread (spawns on the hub's runtime). `None` only with `sensitive` |
| `send_clipboard` | async `send_clipboard(Option<&str>)` | |
| `get_clipboard_settings` / `update_clipboard_settings` | `(ClipboardSettingsPatch) -> Result<ClipboardSettings>` | |
| `get_last_clipboard` | `-> Option<ClipboardContent>` | |
| `notification_posted` | `notification_posted(PostedNotification) -> Result<()>` | Needs `notification_source` |
| `notification_removed` | `notification_removed(&str)` | |
| `list_notification_apps` / `set_notification_app_mode` | `-> Result<Vec<NotificationApp>>` / `(&str, NotificationAppMode)` | |
| `list_notifications` | `(source, NotificationListState, Option<u64>, u32, Option<&str>, Option<&str>) -> Result<Vec<NotificationItem>>` | By `seq`, highest first |
| `list_notification_history_apps` | `(&str) -> Result<Vec<HistoryApp>>` | |
| `notification_action` | async `(source, key, action_id, Option<String>)` | `Unreachable` when the source is offline |
| `notification_dismiss` | async `(source, key)` | Queued (stored) when the source is offline |
| `get_notification_icon` / `get_notification_icon_png` | `(&str) -> Result<Option<String>>` / `Result<Option<Vec<u8>>>` | The path is `<data_dir>/icons/<hash>.png` |
| `clear_notification_history` | `(Option<&str>)` | Dismissed items only |
| `get_notification_settings` / `update_notification_settings` | `(NotificationSettingsPatch)` | |
| `send_files` | async `(device, &[String]) -> Result<Transfer>` | |
| `send_streams` | async `(device, Vec<TransferItem>, Arc<dyn TransferSource>) -> Result<Transfer>` | Android. `send_streams_observed(.., Option<Arc<dyn TransferItemObserver>>)` also reports each item as finished (0.4.0) |
| `set_transfer_writer` | `(Option<Arc<dyn TransferWriter>>)` | Android |
| `accept_transfer` / `decline_transfer` / `cancel_transfer` | async `(&str)` | |
| `list_transfers` / `clear_finished_transfers` | `-> Vec<Transfer>` / `-> u32` | `clear_finished_transfers` sends `transfers_cleared` (only when it removed something) |
| `get_file_settings` / `update_file_settings` | `(FileSettingsPatch)` | |
| `send_link` | async `(device, text)` | |
| `ring` / `stop_ring` / `ring_ended` | async `(device)` / `(device)` / `(Option<&str>)` | |

Foreign traits (Kotlin implements them; Rust can too): `TransferSource.read(item, offset, max_len) -> bytes`, `TransferWriter.begin/write/finish/abort` (failing with `FileAccessError.Failed { reason }`) and, since 0.4.0, the optional `TransferItemObserver.item_finished(transfer_id, item, ok)`. They are called on blocking-pool threads. The built-in writer is `DirTransferWriter`.

### Events

`HubEvent` gained `ClipboardReceived`, `NotificationChanged`, `NotificationHistoryChanged`, `NotificationActionRequested`, `NotificationDismissRequested`, `TransferChanged`, `LinkReceived`, `RingRequested`, `RingStopped`, `RingStateChanged` (JSON names in 09), and in 0.4.0 `TransfersCleared`. A Rust `match` on `HubEvent` needs arms for them or a wildcard. On Android a batch keeps only the last `TransferChanged` of each transfer; every other phase 2 event is delivered.

### The capability framework (`caps.rs`, `streams.rs`)

- `caps::own_capabilities(notification_source)` is the hello's list: `status`, `clipboard`, `notifications` (sink; source too when configured), `files`, `link`, `ring`, each version 1.
- `cap_allowed(peer, cap, my_role)`: this device offers `my_role`, the peer's last hello offers the counterpart, and the user has not switched `cap` off for the peer. Every send and every received message is checked with it, in both directions; `status` now uses it too.
- Control messages `<cap>.<action>` go through `route`: dropped if the peer did not announce `cap`; each module checks role and switch (so a file offer to a device that switched `files` off is declined politely).
- When a session that won the tie-break becomes ready (`on_session_ready`): pending notification dismissals are sent, notification backfill runs, and interrupted transfers wake up to resume. Every session accepts data streams (`accept_streams`); the device that wants content opens them (`streams::fetch`).
- Adding a capability: an ID and version in `caps.rs`, an arm in `route`, a handler that checks `cap_allowed`, and optionally a data-stream request in `streams::serve`.

### Notification history: storage and encryption

- `<data_dir>/history.db`, SQLite, one connection behind a mutex, `secure_delete` on (deleted rows are zeroed in the file). Tables: `items` (collection, source, key, seq, app ID and name, times, active, keep, icon hash, encrypted body), `sync` (per source: epoch and highest contiguous seq held), `pending_dismiss`, `groups` (this device's apps and modes), `policy` (each source's non-`sync` apps), `meta` (own epoch and seq counter per collection, key check).
- Generic over `collection` (`notifications`, and since 0.6.0 `sms` and `calls`; see [Phase 3](#phase-3)): sequence numbers, epochs, sync positions, groups and the backfill exchange are per collection.
- **Encryption.** Title, text and action labels (the body) are encrypted with AES-256-GCM. Key: `BLAKE3 derive_key("AxiHub history at rest v1", device secret key)` gives a master key; each collection's key is `BLAKE3 keyed_hash(master, collection)`. Each body has a random 96-bit nonce and is authenticated with `collection \0 source \0 key` as associated data, so a body cannot be moved to another row. A check value detects a store written under another secret (a new identity): it is emptied, since none of it is readable.
- **What an attacker with the data directory but not the secret can read:** which devices sent notifications; each notification's key (on Android it contains the package name), sequence number, app ID and name, post and dismissal times, state, whether it is kept, and its icon hash; the icons themselves (`<data_dir>/icons/*.png`, plain PNG, which can include contact photos); the app list and modes; the last few clipboard images and long texts of the current run (`<data_dir>/clipboard/`, plain, emptied at start); settings. **Cannot read:** titles, texts and action labels, nor alter one without detection.
- **Where the secret lives decides this:** on Windows it is DPAPI-protected (`secret_key.dpapi`), so the data directory alone does not give it. With the plain-file fallback (`secret_key.hex`: Linux until its store exists, Android when the app passes no `SecretStore`) the secret sits in the same directory and the encryption protects nothing against someone holding the directory.
- Tombstones: when a `no_history` item is dismissed, the source keeps the row without body or icon, so devices that were away learn of it; sinks delete the row.

### Data directory additions

| Path | Content |
|---|---|
| `features.json` | Clipboard, notification (`show_from_others`, `history_days`, `silent_devices`) and file settings (`receive_dir`, `auto_accept`, `open_links`) |
| `history.db` | The history store above |
| `icons/<sha256>.png` | Notification icons (own and fetched), not encrypted |
| `clipboard/` | The last 8 clipboard images or long texts, by hash; emptied at start |
| `<receive_dir>/.axihub-partial/` | Partial received files (built-in writer); deleted after a week |

### What each shell must implement

Desktop (Tauri):
1. Start with `notification_source: false` and `default_receive_dir` = the user's Downloads folder + `AxiHub`.
2. Clipboard listener → `clipboard_local_changed` (pass `None` with `sensitive: true` for content marked private); on `ClipboardReceived` with `apply`, write `text` or the image at `data_path` to the clipboard. A hotkey → `send_clipboard`.
3. On `NotificationChanged`: a toast when `present`, with reply for `input` actions (`notification_action`) and dismissal (`notification_dismiss`); withdraw the toast when `state` becomes `dismissed`. Icons: `get_notification_icon` (expose `<data_dir>/icons` to the web view) or `get_notification_icon_png`. History view per device: `list_notifications` (page with `before_seq`), the app filter from `list_notification_history_apps`, reload on `NotificationHistoryChanged`, drop items with `stored: false`. Settings: `show_from_others`, `history_days`, per-device silent (`silent_devices`).
4. Files: drag and drop or a picker → `send_files`; a transfers list from `TransferChanged` / `list_transfers`; `clear_finished_transfers`; accept or decline when `auto_accept` is off.
5. `LinkReceived`: open it in the browser when `FileSettings.open_links`, else a toast.
6. `RingRequested`: play a sound until the user stops it (→ `ring_ended`) or `RingStopped` arrives. Show `RingStateChanged` for rings it requested.
7. Add arms (or a wildcard) for the new `HubEvent` variants in its `match`.

Android:
1. Start with `notificationSource = true`; call `setTransferWriter` with a MediaStore Downloads writer: `begin` creates or reopens a pending item and returns its current length (0 if it cannot append), `write` appends, `finish` clears `IS_PENDING` and returns the content URI, `abort(discard)` deletes it when `discard`.
2. Pass a Keystore-backed `SecretStore`: without it the history key derives from a secret stored in plain text next to the history.
3. Notification listener → `notificationPosted` (skip ongoing ones and AxiHub's own presentations; icon as PNG of at most 512 KiB) and `notificationRemoved`; perform `NotificationActionRequested` (RemoteInput for `input` actions) and cancel on `NotificationDismissRequested`; per-app mode UI (`listNotificationApps`, `setNotificationAppMode`).
4. Sink: Android notifications grouped by source device for `present` items, with reply; the history view as on desktop.
5. Clipboard writer in the foreground service on `ClipboardReceived`; the tile and share entry → `clipboardLocalChanged` then `sendClipboard`; the shell worker when available.
6. Share target and picker → `sendStreams` with a `TransferSource` over the content URIs (`read(item, offset, maxLen)` must accept any offset, for resume).
7. Links by `openLinks`; ring at alarm volume, `ringEnded` when silenced.
8. Regenerate the Kotlin bindings (the phase 1 bindings lack every phase 2 type and method; `HubConfig` gained two fields with defaults).
9. (0.4.0) Optionally pass a `TransferItemObserver` to `sendStreams` and close the file descriptor of an item in `itemFinished`; drop the ids of `TransfersCleared` from the transfers list; `PairedDevice.addresses` is there to match devices to adb entries or to show.

## Phase 3

Core 0.6.0 (2026-11-28). The contract is [10](../docs/10-phase3-contract.md), the wire messages [04](../docs/04-protocol.md#phase-3-messages-as-built-core-060-2026-11-28).

### Commands

Same names as the contract. `Hub` methods are sync unless marked async; `AxiHub` (UniFFI) has the same methods, all blocking, with `String`/`Option<String>` arguments (`add_activity` takes a `Map<String, String>` in Kotlin).

| Contract command | `Hub` (Rust) | Notes |
|---|---|---|
| `get_network_health` | `-> NetworkHealth` | Local reads only |
| `get_last_clipboard_for` | `(&str) -> Result<Option<ClipboardRecord>>` | This run only |
| `list_remote_notification_apps` | async `(source) -> Result<Vec<NotificationApp>>` | A data-stream request to the source; `Failed` for a 0.4.0 source |
| `set_remote_notification_app_mode` | async `(source, app_id, NotificationAppMode)` | `Failed` when the source refuses |
| `list_activity` / `clear_activity` / `add_activity` | `(Option<&str>, Option<u64>, u32)` / `(Option<&str>) -> u32` / `(kind, Option<&str>, HashMap<String, String>) -> ActivityEntry` | |
| `sms_upsert` / `sms_removed` | `(Vec<PostedSms>)` / `(Vec<String>)` | Needs `sms_source`. At most 500 per call, one transaction each |
| `sms_set_info` | `(Option<String>, Vec<SimInfo>)` | |
| `sms_send_result` | async `(request_id, bool, Option<String>, Option<String>)` | |
| `list_sms_threads` | `(source, Option<u64>, Option<&str>, u32, Option<&str>) -> Vec<SmsThread>` | Cursor: the last thread's `last.time` and `thread` |
| `list_sms` | `(source, thread, Option<u64>, Option<&str>, u32) -> Vec<SmsMessage>` | Cursor: the last message's `time` and `id` |
| `send_sms` | async `(source, address, body, Option<u32>) -> SmsSendRequest` | Returns in `Queued` |
| `sms_mark_read` | async `(source, thread)` | |
| `list_sms_sims` / `clear_sms_history` | `(source)` / `(Option<&str>)` | |
| `get_phone_apps` | `(source) -> PhoneApps` | A phone's `messaging_app_id` and `dialer_app_id` (each `None` while unknown or while `sms` / `calls` is off for it), to hide those apps' notifications from its notification list; `PhoneAppsChanged` when it changes |
| `get_sms_settings` / `update_sms_settings` | `(SmsSettingsPatch)` | |
| `calls_set` / `calls_set_info` | `(Vec<PostedCall>)` / `(Option<String>)` | Needs `calls_source` |
| `call_log_upsert` / `call_log_removed` | `(Vec<PostedCallRecord>)` / `(Vec<String>)` | |
| `call_request_result` | async `(request_id, bool, Option<String>)` | |
| `list_calls` | `(Option<&str>) -> Vec<CallInfo>` | |
| `call_action` / `dial` | async `(source, call_id, CallAction)` / `(source, number, Option<u32>)` | Wait for the phone's answer, at most 10 s |
| `list_call_history` | `(source, Option<u64>, Option<&str>, u32, Option<&str>) -> Vec<CallRecord>` | Cursor: `time` and `id` |
| `media_set` / `media_art` | `(Vec<PostedMediaSession>, Option<MediaVolume>)` / `(art_key, Vec<u8>)` | Needs `media_source` |
| `list_media` / `get_media` | `-> Vec<MediaState>` / `(source) -> Option<MediaState>` | |
| `media_command` / `set_media_volume` | async `(source, session_id, MediaAction, Option<u64>)` / `(source, u32)` | |
| `get_media_art` / `get_media_art_bytes` | `(&str) -> Result<Option<String>>` / `Result<Option<Vec<u8>>>` | `<data_dir>/art/<hash>.png` or `.jpg` |
| `set_storage_provider` | `(Option<Arc<dyn StorageProvider>>)` | Android. `None`: nothing served on Android, the built-in provider on desktops |
| `get_storage_settings` / `update_storage_settings` | `-> StorageSettings` / `(StorageSettingsPatch)` | The built-in provider's shared folders |
| `storage_roots` / `storage_list` | async `(device) -> Vec<StorageRoot>` / `(device, root, path, Option<&str>, u32, StorageSort, bool) -> StorageListing` | |
| `storage_thumbnail` / `storage_thumbnail_bytes` | async `(device, root, path, u32) -> Option<String>` / `Option<Vec<u8>>` | `<data_dir>/thumbs/` |
| `storage_fetch` | async `(device, root, &[String], Option<&str>) -> Transfer` | `origin: Storage` |
| `storage_open` | async `(device, root, path) -> String` | `<data_dir>/open/`, at most 256 MiB |
| `send_files_to` | async `(device, &[String], root, dir_path) -> Transfer` | |
| `screen_start` | async `(device, ScreenRequest, Arc<dyn ScreenPacketSink>) -> ScreenSession` | Needs `screen_sink` |
| `screen_stop` / `screen_input` / `screen_request_keyframe` | async `(session)` / `(session, Vec<ScreenInput>)` / `(session)` | `screen_stop` works on both roles |
| `list_screen_sessions` | `-> Vec<ScreenSession>` | Not ended, both roles |
| `screen_accept` | async `(session, i32, i32, i32, bool, ScreenControl, Arc<dyn ScreenSourceHandler>)` | Needs `screen_source` |
| `screen_decline` / `screen_end` | async `(session, reason)` | |
| `screen_push_video` / `screen_push_audio` | `(session, bool, bool, i64, Vec<u8>)` / `(session, i64, Vec<u8>)` | Sync: a short lock, never the network (encoder and sound threads) |
| `screen_source_changed` | async `(session, i32, i32, i32, ScreenControl)` | |

Foreign traits (Kotlin implements them): `StorageProvider` (`roots`, `list`, `stat`, `read`, `thumbnail`, `create`, `write`, `finish`, `abort`, failing with `FileAccessError`; called on blocking-pool threads), `ScreenPacketSink` (`video`, `audio`, `ended`) and `ScreenSourceHandler` (`input`, `keyframe_requested`, `set_bitrate`), both called on one thread per session, in order, never under a core lock. Their numeric types (`Int`, `Long`, `Float` in Kotlin) match the Android screen engine's own contract (`ScreenContract.kt`), checked against bindings generated on 2026-11-28. The built-in desktop provider is `DirStorageProvider` (public, for tests and tools).

### Events

`HubEvent` gained `NetworkHealthChanged`, `ClipboardExchanged`, `RemoteNotificationAppsChanged`, `ActivityAdded`, `SmsChanged`, `SmsRemoved`, `SmsHistoryChanged`, `SmsSendChanged`, `SmsSendRequested`, `SmsMarkReadRequested`, `CallsChanged`, `CallHistoryChanged`, `CallActionRequested`, `DialRequested`, `MediaChanged`, `MediaArtRequested`, `MediaCommandRequested`, `MediaVolumeRequested`, `ScreenChanged`, `ScreenStartRequested`, `ScreenStopped`, `PhoneAppsChanged` (JSON names in 10). A Rust `match` on `HubEvent` needs arms for them or a wildcard. On Android a batch keeps only the last `NetworkHealthChanged`, and the last `MediaChanged` of each source; `CallsChanged` and the screen events are never dropped. The first batch after start also carries the current `NetworkHealthChanged`.

### How it is built

- **Capabilities** (`caps.rs`): `own_capabilities(&HubConfig)` now takes the configuration. `sms`, `calls` and `media` are offered as sink by every device and as source with their flag; `notifications` is version 2. When a session becomes ready, a source first sends what it holds (calls in progress, what plays, the SMS info), then the sink's backfills run (notifications, SMS, call log). When the last session to a device ends, `on_peer_lost` drops that device's calls and media (with an event) and its ring state.
- **Synced collections** (`synced.rs`): SMS and the call log are history collections like notifications (per-collection `seq`, epoch, `history.fetch` backfill), with a generic source rule (store and give a new `seq` only on a change, in one transaction per call; deletions become tombstones, kept 180 days) and sink rule (replace only with a higher `seq`; tombstones delete; the sink's own retention). Each collection supplies its wire form (`Spec`).
- **The history store** (`history.rs`) gained a `Tx` view: every operation runs on one connection, alone or many in one transaction (`HistoryStore::batch`), which an import or a backfill of thousands of messages needs. New: a clear `flags` column (SMS: unread; added to an older store with `ALTER TABLE`, which older cores ignore since they name their columns), time-ordered queries with a `(time, key)` cursor, per-group figures (count, unread, newest time), retention by time for sinks, and the `activity` table. SMS bodies are encrypted like notification text (everything but IDs, thread, time and the unread flag); call log bodies (number, name, kind, duration); activity details (bound to device and entry ID).
- **Network health** (`health.rs`) is computed on the manager's one-second tick from iroh's home relay status and net report, the mDNS instance and the advertised address set. The relay latency needs iroh's `unstable-net-report` feature (an API gate only; the version is pinned by `Cargo.lock`).
- **The activity record** (`activity.rs`): `record_activity(kind, device, detail)` for every module; the connection kinds follow the 30 s grace described in 10.
- **Media** (`media.rs`): the own state is sent by a paced task (`paced`, at most every 250 ms, newest wins).
- **Storage** (`browse.rs`): what a device offers is no longer fixed at start (`Inner.own_caps` is a lock; `refresh_own_caps` recomputes it and sends the hello again when storage comes or goes). `check_path` is the syntax check every path passes on both sides; `resolve` the built-in provider's containment after canonicalisation. A copy (`storage_fetch`) is an incoming transfer of the ordinary machinery with a `Pull` (`files.rs`): its items are read with `storage.get`. An upload (`send_files_to`) is an ordinary offer with a `target`, written through the receiver's provider (`ProviderWriter`). Desktop thumbnails use the `image` crate (PNG and JPEG, pure Rust, with decoding limits), not on Android.
- **Screen** (`screen.rs`): sessions of both roles; a `PacketQueue` per source session with the drop-to-key-frame rule (unit-tested on plain data); one `CallThread` per session for the shell's callbacks; one data stream per session for the packets (14-byte header). The manager's tick runs the timeouts (`screen_sweep`).

### Data directory additions

| Path | Content |
|---|---|
| `features.json` | Also `sms` (`show_from_others`, `keep_days`) and `notifications.allow_remote_app_modes` |
| `history.db` | Also collections `sms` and `calls`, the `flags` column and the `activity` table |
| `art/<sha256>.png\|jpg` | Media pictures (own and fetched), the newest 64, not encrypted |
| `features.json` `storage` | The shared folders (absent: the receive folder) |
| `thumbs/` | Thumbnails of other devices' files, at most 200 MiB, not encrypted |
| `open/` | Quick-look copies of other devices' files; emptied at start |

### What each shell must implement

Desktop (Tauri):
1. Start with `media_source: true` and `model` from the system; give a `StatusProvider` that fills `wifi_name` only if the app has location access (otherwise leave it null).
2. Add arms (or a wildcard) for the new `HubEvent` variants; struct literals of `NotificationSettingsPatch`, `NotificationSettings`, `LocalStatus` and `DeviceStatus` need the new fields (or `..Default::default()` for the patch).
3. The views and actions of 10: conversations, send, a toast with reply for `SmsChanged.present`; the incoming-call surface on `CallsChanged.ring`; media controls; network health; the phone's notification apps; a phone's notification list without the notifications of its `get_phone_apps` (reloaded on `PhoneAppsChanged`), as Messages and Calls show them; activity; the last clipboard per device.
4. Storage: a file browser per device (`storage_list`, thumbnails from `<data_dir>/thumbs/`, `storage_fetch`, `storage_open`, `send_files_to`), and the shared folders setting (`update_storage_settings`). Screen: start with `screen_sink: true`, feed the existing player from a `ScreenPacketSink` when adb is not available.

Android:
1. Start with `smsSource`/`callsSource` when the device has telephony and the permissions, `mediaSource = true`, `model`.
2. At every start: `smsSetInfo(defaultSmsApp, sims)` and `callsSetInfo(dialerApp)`.
3. SMS source: a content observer → `smsUpsert` in batches of at most 500 (the first import newest first, in the background), deletions → `smsRemoved`; answer `SmsSendRequested` with `smsSendResult` and report the sent message with `smsUpsert`; `SmsMarkReadRequested` when allowed.
4. Calls source: telephony state → `callsSet` (the full list on every change), the call log → `callLogUpsert` / `callLogRemoved`; answer `CallActionRequested` / `DialRequested` with `callRequestResult`.
5. Media source: sessions → `mediaSet`; answer `MediaArtRequested` with `mediaArt`; perform `MediaCommandRequested` / `MediaVolumeRequested`.
5a. Storage: `setStorageProvider` with a provider over shared storage (keeping every access inside its roots and leaving out `Android/data` and `Android/obb`), again when roots appear or go.
5b. Screen: start with `screenSource` when the user enabled it and `screenSink = true`; wire the engine as `android/docs/screen-engine.md` describes (a thin adapter between its types and the generated ones).
6. Regenerate the Kotlin bindings. Checked on 2026-11-28 with core 0.6.0 and the bindgen binary the Android project builds (output to a scratch folder, not compiled): generation succeeds; every function and record of the 0.4.0 Kotlin keeps its signature, and every new record field has a default. A `when` expression over `HubEvent` without `else` needs the new branches.

## Changes in 0.6.0

Core 0.4.0 to 0.6.0 (2026-11-28; there was no core 0.5.0, the 0.5.0 apps ran core 0.4.0).

1. **Phase 3** (above): SMS, calls, media, network health, the clipboard per device, a source's notification apps from afar, the activity record, the device model and the Wi-Fi name (part A); storage and the screen without debugging (part B).
2. **Compatibility with 0.4.0.** New hello and status fields are optional and left out when unknown; the new capabilities are never sent to a device that does not announce them; a 0.4.0 notification source answers the new requests with an error, which becomes `failed`. Checked on this PC against the CLI built from the 0.4.0 source (see [Wire protocol](#wire-protocol)).
3. **Breaking for the shells** (Rust): new `HubEvent` variants; new fields without a `Default` on `NotificationSettings`, `LocalStatus`, `DeviceStatus`, `SelfInfo`, `PairedDevice` and `HubConfig` (a literal needs them; `HubConfig::new` is unchanged); `NotificationSettingsPatch` gained a field (`..Default::default()` keeps literals compiling); `caps::own_capabilities` takes `&HubConfig` and whether storage is served; `Transfer` gained `origin`, `SmsThread` gained `matched`; `StartOptions` gained a hidden `timing` (a literal without `..Default::default()` needs `timing: None`); `update_file_settings` and `update_storage_settings` are on `Hub` as before. Kotlin: none beyond exhaustive `when` expressions over `HubEvent`, and `Transfer(...)` / `SmsThread(...)` constructed by hand (generated with defaults where possible; `Transfer.origin` has none).

## Changes in 0.4.0

Core 0.3.0 to 0.4.0 (2026-11-14). No wire change ([04-protocol.md](../docs/04-protocol.md) is unchanged): a 0.4.0 device talks to 0.3.0 and 0.2.1 devices as before.

1. **`PairedDevice.addresses: Vec<String>`** (last field; Kotlin `List<String> = listOf()`). The IP addresses (no ports) the core currently knows for the device: those of the live connection's paths (relay paths have none) and those local discovery lists for it (its latest mDNS announcement while mDNS still sees it, and the last addresses `add_nearby_hint` gave). IPv4 before IPv6, each ascending, no duplicates, empty when unknown. It is not the dial list (which also keeps older addresses until a dial fails). Kept current as discovery, the hint list and the connection's paths change, and carried by `paired_changed`; a change of the addresses alone is sent at most once every 3 s (the manager's one-second tick sends one that was held back), so a flicker of IPv6 privacy addresses cannot cause an event storm. Every other `paired_changed` carries the current addresses too. Tests: `core/tests/addresses.rs` (online device, the event agrees with `list_paired`, twenty address changes in two seconds give one event at once and one after the limit) and `core/tests/discovery.rs` (`a_vanished_peer_is_shown_offline_within_seconds`: addresses present while announcing, empty after it left).
2. **Stable nearby list**: see [Discovery](#discovery). Tests (`core/tests/discovery.rs`): `nearby_list_is_stable` runs three hubs for 25 s untouched and then 40 s with a third of the received mDNS answers dropped (a test hook that imitates lossy multicast): no list change, no `nearby_changed`, no `[nearby]` info line; `a_vanished_peer_is_shown_offline_within_seconds` also checks that a killed device leaves the nearby list within 9 to 22 s (15.0 s measured); `rebuilds_and_network_changes_keep_a_hub_discoverable` also checks that devices that keep announcing are still listed more than 20 s after a rebuild. Measured in this PC's loopback and LAN setup: no peer expiry in 90 s with three hubs and no loss; with 33 % of answers dropped and the old 3 s limit each hub had 2 to 3 expiries in 40 s, with the floor none. (The flapping itself was not reproduced on real Wi-Fi devices here.)
3. **One `transfer_changed` per real change.** The event is sent when the state, the error text or the saved paths change, and for progress (at most four times a second) only while the bytes done changed and the transfer is not finished. Before, any bookkeeping touch of a transfer more than 250 ms after the last event repeated the last one: a cancelled transfer was reported up to three times (the cancel, the read loop noticing, clearing the `running` flag). Test: `files_links_and_ring` asserts that no two consecutive events of a transfer are identical and that a cancel is reported once per side (it failed with the old logic on the interrupted-and-resumed transfer).
4. **`transfers_cleared` event** (`HubEvent::TransfersCleared(TransfersCleared { ids })`, JSON `{"event": "transfers_cleared", "payload": {"ids": [...]}}`): `clear_finished_transfers` sends it with the removed ids (not when nothing was removed), and so does the automatic dropping of the oldest finished transfers beyond 100. Android batches deliver it like every non-state event.
5. **Kotlin defaults on the patch records.** Every field of `SettingsPatch`, `ClipboardSettingsPatch`, `NotificationSettingsPatch` and `FileSettingsPatch` has the UniFFI default `None`, so Kotlin writes `ClipboardSettingsPatch(autoSend = false)`; positional calls still compile.
6. **`TransferItemObserver`** (optional companion of `TransferSource`): `item_finished(transfer_id, item, ok)` is called once for every data stream the other device opened for an item, after the last `read` of that stream: `ok` when every byte was sent, not `ok` when the stream failed, the connection dropped or the transfer was cancelled. After `ok == false` the item may be asked for again (resume), so reopen on demand. Items nobody asked for get no call. A shell holding file descriptors can close each one there instead of at the end of the transfer. **Compatibility:** UniFFI does not allow default methods in a foreign trait (the macro refuses), so the callback is a separate trait; `TransferSource` is unchanged, so every existing implementer, Rust or Kotlin, compiles as it did. It is passed as an optional last argument: Kotlin `sendStreams(deviceId, items, source, observer = null)` (existing calls compile), Rust `Hub::send_streams_observed(.., Some(observer))` (`Hub::send_streams` is unchanged). Test: `files_links_and_ring` (a cancelled item is reported `(0, false)`, an interrupted and resumed one `false` then `true`, two complete items `true` each).

## Data directory

| File | Content |
|---|---|
| `secret_key.dpapi` | Windows: the key, encrypted with DPAPI for the current user |
| `secret_key.hex` | **Insecure fallback**: the key in plain hex (Linux and Android until their stores exist) |
| `settings.json` | `device_name`, `start_at_login`, `local_network_only`, and the last UDP port |
| `paired.json` | Paired devices: name, type, platform, pairing time and method, last hello's capabilities, disabled capabilities |
| `logs/` | `export_logs` output |

A spike S1/S2 data directory (`identity.json`, `trusted.json`) is imported on first start: the key moves into the secret store and the plain-text `identity.json` is deleted; `trusted.json` is converted to `paired.json` and left in place. A key in `secret_key.hex` is likewise moved into a better store (DPAPI) when one is in use, and the plain file deleted.

`SecretStore` is a UniFFI foreign trait (`load_secret_key() -> bytes?`, `store_secret_key(bytes)`, `describe()`, failing with `SecretStoreError`), so the Android app implements it in Kotlin. The core generates the key on first run and checks the store returns it before deleting any imported plain-text copy.

## Behaviour

### Discovery

- mDNS through `iroh-mdns-address-lookup` (patched), service `axihub0` (`_axihub0._udp.local.`). Instance name: the key in lowercase base32 (52 characters). TXT `user-data`: `axihub/0;t=<type>;n=<name>`, at most 245 bytes.
- **Which interfaces:** mDNS joins and sends on the device's real LAN IPv4 addresses (the spike S2 fix). They come from the operating system's interface list (`netdev`), leaving out interfaces that are down, loopback, tunnels or PPP, that have a hypervisor or Docker MAC prefix, or whose name or description marks them as virtual or VPN (`vEthernet`, `Hyper-V`, `WSL`, `VirtualBox`, `VMware`, `Docker`, `Tailscale`, `ZeroTier`, `WireGuard`, `OpenVPN`, `TAP-Windows`, `Bluetooth`, `Teredo`, `ISATAP`; Unix names such as `docker*`, `br-*`, `veth*`, `virbr*`, `tun*`, `tap*`, `wg*`, `utun*`, `dummy*`, `rmnet*`, `ccmni*`, `p2p*`). If that leaves no IPv4 address, the core falls back to every private or link-local IPv4 address iroh reports, as the spike did.
- **What is advertised:** an `AddrFilter` on the mDNS lookup keeps only addresses of those interfaces: private and link-local IPv4, unique-local and global IPv6. Virtual adapters and the public address learned from a relay are not advertised. Checked on this PC on 2026-11-13: the advertisement held `10.0.0.2` and the Ethernet IPv6 addresses only, not `172.16.0.1`/`172.16.1.1` (Hyper-V) or the public IPv4.
- The name goes only into the local advertisement. The public pkarr publisher is wrapped so it never publishes user data, and publishes only the relay URL (iroh's default filter).
- **When the interfaces are read:** at start, on `network_changed()`, when the list of IP addresses in iroh's own address watch changes (relay changes and repeated updates do not count), and when discovery is rebuilt. Never on a timer. On Android the interface type is not used: `netdev` reads it from `/sys/class/net`, which SELinux denies to apps, so a denied read cannot change the result. The summary line counts the reads.
- **When mDNS is rebuilt:** only when the LAN IPv4 interface set changes, on `restart_discovery()`, or by the self-check. A change of the advertised addresses alone updates the advertisement in place (the address filter reads a shared set; `MdnsAddressLookup::republish`). Rebuilds are serialised, and the old instance is dropped before the new one is built.
- **Announcement floor:** swarm-discovery's rate limit keeps a device quiet in a round once two others have answered; a device that always hears queries late (Wi-Fi power save) can then stay quiet indefinitely. The vendored swarm-discovery answers anyway after 2 s without an answer of its own (`net::ANNOUNCE_FLOOR`).
- **Self-check:** every 10 s the core reads the discoverer's counters. If nothing was sent for 45 s on two checks in a row while a LAN interface exists, or the discoverer stopped, it logs a warning with the counters and rebuilds discovery (at most once a minute, backing off to 15 minutes while the problem persists). Sends that do not complete within 2 s count as failed instead of stalling the sender.
- **Summary:** one `[mdns] summary:` line at info level a minute after each (re)build and every five minutes: instance number, interfaces, when and why it was built, queries and answers sent (forced by the floor, held back by the rate limit), failed and timed-out sends with the last error, queries and answers heard and own answers heard back, swarm size, nearby counts by source, peer expiries, interface reads, address updates and rebuilds.
- **A steady nearby list (0.4.0).** swarm-discovery drops a peer after about one second per swarm member without an answer from it (2.1 s with one other device, 3.2 s with two), a figure that assumes no multicast packet is lost and every device answers on schedule. On Wi-Fi a device that was still there was therefore dropped and rediscovered every few seconds (spike S2's tablet, the phone's log of 2026-11-14: `[nearby] 'Study PC' ... via mdns` every few seconds). Three layers: (1) the vendored swarm-discovery never drops a peer before 10 s of silence (`net::PEER_EXPIRY_FLOOR`; with the 2 s announcement floor that tolerates about three lost answers in a row; larger swarms keep their longer upstream figure); (2) an entry mDNS reports gone stays listed 5 s more (`EXPIRY_GRACE`), and a sighting inside that time is not news: no log line at info level, no event, no new dial unless the addresses changed; (3) `nearby_changed` is sent only when the list differs from the last one sent. **A device that really disappears leaves the list 10 to 16 s after its last answer** (measured: 15.0 s after its process was killed). Entries known only from mDNS get 20 s (`REBUILD_GRACE`) to be seen again after discovery is rebuilt, because a new mDNS instance knows no peers and could never report the ones that left meanwhile. Entries from `add_nearby_hint` (NsdManager) do not expire.
- **The `[nearby]` log lines** say changes only, at info level: `appeared` for a new device and `changed: was ..., now ...` for a new name or type, plus `is gone` when it leaves. Re-sightings and address changes are debug lines. The `[mdns] summary:` line counts `peer expiries`; a device that keeps announcing should add none.

### Connection manager

- Every paired device gets one live session when reachable. Dials happen at start, when the device appears on the LAN or its addresses change, after pairing, after `network_changed()`, after the LAN addresses change, and 1 s after a session drops.
- A failed dial is retried after 1, 2, 4 ... 60 s (±20 % jitter) and drops the device's cached LAN addresses. The device shows as `connecting` during the first three attempts after a trigger and whenever it is on the LAN; later background retries leave it `offline`.
- Graceful close: finish the control stream, wait for the acknowledgement, then close (spike S1). The dialling side closes the connection.
- **Tie-break** (when two connections exist between the same devices), applied by each side when the second finishes its hello:
  1. Both dialled by the same device: keep the newer.
  2. Dialled by different devices and ready more than 5 s apart: keep the newer (one side restarted while the other still held the old connection).
  3. Otherwise (both dialled at once): keep the connection dialled by the device with the **lower device ID** (the 32-byte keys compared as unsigned bytes, the same order as comparing the hex IDs as strings).

  The loser is closed gracefully with close code 3. In the rare case where the two sides classify differently around the 5 s mark, both connections close and the manager redials. To make case 3 rarer, the higher-ID device waits 1.5 s before automatic dials triggered by discovery or pairing.
- A paired device that closes our connection with code 1 ("not paired") has unpaired this device while it was away (it missed `pair.revoke`), so it is removed here too.
- **Liveness:** iroh sends QUIC keep-alives on every path after 5 s without traffic, so a reachable device produces received packets every few seconds. On its existing 1 s tick the manager reads each session's received-datagram counter (a local read: no traffic, no extra timer). After 6 s with nothing received it sends one `hub.ping`; no answer within 3 s closes the session and the device shows `offline` (measured on this PC: 10.0 s after the other core was killed, against more than 30 s before). Background redials after such a loss stay invisible (`offline`, not `connecting`) until the device is seen again or the user pings it. A quiet but reachable device costs nothing extra; a suspected one costs one ping.

### Pairing

- Confirmation code with commit-and-reveal; token with a proof bound to the connection. All whitespace is removed from a token before parsing. Derivations and messages are those of spikes S1 and S2 (pinned by known-answer tests).
- Code requests are considered only while `set_pairing_open(true)`. Token requests only while an offer exists; a token is single use and three wrong proofs cancel the offer.
- Per requesting key: one request per 3 s (a refused retry restarts the window). At most three incoming sessions wait for answers at once.
- Every session ends within 90 s.
- After pairing, both sides dial; the tie-break settles the duplicate.

### Status

- `StatusProvider` supplies `LocalStatus {battery_percent, charging, network}`; `charging` means "on external power". `SystemStatusProvider`: Windows `GetSystemPowerStatus` (a desktop without a battery reports `null`), Linux `/sys/class/power_supply` (not yet run on Linux), network type from the interface with the default route.
- Polled every 15 s and on `status_changed()`. A change goes to each connected device at most once every 30 s, counted per device (the newest value when that device's window ends). A newly connected device gets the current value right after the hello, which starts its window.
- Sent only to devices whose hello offers `status` with role `sink`; accepted only from devices offering `source`; neither when `status` is switched off for that device (switching it off also clears the stored value).

### Settings

- `device_name`: 1 to 200 bytes after trimming, no control characters. A change updates the mDNS advertisement, is sent to connected devices as a new `hub.hello`, and emits `self_changed`.
- `local_network_only`: relays disabled and no pkarr or DNS lookup; mDNS only. Changing it rebinds the endpoint: sessions close and come back within seconds, and the nearby list is rebuilt.
- `start_at_login`: stored only.

## Wire protocol

Phase 2 adds capability messages and data streams, defined in [docs/04-protocol.md](../docs/04-protocol.md#phase-2-messages-as-built-core-030-2026-11-14). Checked on 2026-11-14 against a hub built from the phase 1 code (core 0.2.1, the CLI of the snapshot taken before phase 2, on this PC, local-network-only with a private mDNS service): token pairing in both directions, automatic connection, status exchanged both ways, capabilities (`[status]` one way, all six the other), three pings each way, no warnings.

Phase 3 (0.6.0) adds capabilities and data-stream requests ([docs/04-protocol.md](../docs/04-protocol.md#phase-3-messages-as-built-core-060-2026-11-28)) and two optional fields (`hub.hello` `model`, `status.update` `wifi_name`). Checked on 2026-11-28 against the CLI built from the 0.4.0 source (exported with `git archive` from the 0.4.0 commit and built in its own target directory) on this PC, local-network-only with a private mDNS service and separate data and receive folders: code pairing (0.6.0 initiating), clipboard both ways, a notification each way live, a file each way (300 kB and 200 kB, byte-identical), ring with `ring_ended` from the 0.4.0 side, a link, a ping, and backfill both ways (each side posted a notification while the other was stopped; the restarted side received it marked as backfill). The 0.6.0 side's SMS, call and media messages were never sent to the 0.4.0 side (it does not announce them), and `list_remote_notification_apps` to it failed with "that device runs an older AxiHub version". No warnings on either side.

ALPN `axihub/0`, one control stream per connection, 4-byte big-endian length plus JSON envelope `{v, id, type, re, body}`. Compatible with the S2 test app 0.1.1 and the S1/S2 desktop binaries: same envelope, `hub.hello`/`hub.ping`/`hub.pong`, `pair.request`/`pair.commit`/`pair.nonce`/`pair.confirm`/`pair.result`/`pair.reject`, same token format and derivations. Checked on 2026-11-13 against the S2 core (the `axihub-pc-peer` binary of spike S2, which is not part of the public repository): code pairing in both directions, token pairing in both directions, and pings both ways.

Additions (older peers ignore them):

| Message or code | Meaning |
|---|---|
| `hub.hello` `capabilities` | `[{"id": "status", "roles": ["source", "sink"], "v": 1}]` (was always empty). Capability version is `v` on the wire, `version` in the API |
| `hub.hello` again | Sent on a live session when the device name changes |
| `status.update` | `{battery_percent, charging, network, updated_at}` |
| `pair.revoke` | `{}`; on a live session, or as the first message of a new connection |
| Close code 3 | Duplicate connection closed by the tie-break |
| `pair.reject` "cancelled by user" | The answering side cancelled the session |

Behaviour differences from the spikes that a peer can notice: incoming code requests are refused (`pair.reject` "not accepting pairing requests") unless pairing is open (the S2 app accepted them whenever it ran); token requests are refused with "no active pairing offer" unless an offer exists (unchanged); this core dials paired devices by itself and closes duplicate connections.

## Not done yet

- Phase 2: transfers and the last clipboard content are not kept across a restart (an interrupted file resumes only while both cores keep running); the desktop as a notification source; icons and media pictures are not encrypted.
- Phase 3: screen audio is carried and paced but has only been tested with synthetic bytes, not real Opus. Desktop thumbnails are made for PNG and JPEG only (no video frames, no HEIC). `send_files_to` takes files, not folders. The built-in desktop status provider does not read the Wi-Fi name. Call log entries are kept on sinks without a time limit. The activity record and the per-device clipboard of other devices are not shared between devices (each device records what it saw).
- Linux `SecretStore` (Secret Service, KWallet) and the Android Keystore one: the shells' job, through the trait.
- Linux battery reading compiles only on Linux and has not been built or run (no Linux toolchain here).
- IPv6 mDNS on Android probably joins `dummy0` (spike S2); IPv4 carries discovery. The core passes IPv4 interfaces only.
- Pairing over the internet works only by token (code pairing needs the device in `list_nearby`).
- No message-level read timeouts on hub sessions (liveness is judged on received packets, see the connection manager); messages are capped at 1 MiB.
- The cause of the tablet's discovery stall of 2026-11-13 is not established; the floor, the send timeout and the self-check cover the likely causes (see `vendor/swarm-discovery/PATCH.md`). Look for `[mdns] summary` and `self-check` lines in a device's log.
- `NearbyDevice.platform` is filled only for paired devices. Carrying it in the advertisement would break the S2 app's parser, which expects `t=` then `n=` as the only fields.

## Tests

- `cargo test -p axihub-core --lib`: unit tests for code and proof derivation (known-answer values computed independently), token parsing and expiry, the tie-break, backoff, rate limiting, the trust store, settings, secret stores (including DPAPI on Windows), the LAN interface filter, status rate limiting per device, the host name, typed secret store errors, JSON shapes, event coalescing.
- `cargo test -p axihub-core --test discovery`: several hubs in one process with real mDNS (a private service name): a burst of `network_changed()` calls does not rebuild discovery and a hub started afterwards still finds the first one; eight concurrent `restart_discovery()` calls run one after the other and the hub keeps announcing; six hubs find each other within seconds and each announces itself at least four times in 15 s; the self-check rebuilds a silenced discoverer; a paired core killed without closing (its runtime shut down) is shown offline within 13 s (10.0 s measured). Needs multicast on one LAN interface.
- `cargo test -p axihub-core --test phase2`: three tests with real hubs in one process (local-network-only, private mDNS service). Clipboard: both ways with no echo (text, CRLF text, a re-encoded image), sensitive content (also with no content), a burst ending with the newest, `auto_send` off and the manual path, an image over a data stream, size limits on both sides, the capability switched off both ways. Notifications across three hubs: posted on A appears on B and C with its icon; a reply from B reaches A; a dismissal on C reaches A and B; B offline, A posts and updates, B restarts and backfills without presenting; search, filter, paging, history apps, a silent device; `no_history` and `off` on every hub; switching a mode purges history everywhere; a dismissal queued while A was offline is delivered after its restart; histories survive restarts; clearing; the capability switched off. Files: a file and a folder, no overwrite, cancelled midway by the receiver and by the sender, interrupted by a dropped connection and resumed (from 3 MiB in the logged run), decline and manual accept, declined when switched off, clearing finished transfers; link; ring with `ring_state_changed` and `ring_ended`; an offline device failing at once.
- Phase 2 unit tests: capability roles and switches in both directions (`caps`); echo prevention, newest wins, the outbox (`clipboard`); seq ordering, `no_history`, `off` and pending dismissals, retention on backfill, wire limits (`notifications`); the encryption round trip and binding, listing and paging, backfill selection with tombstones, retention, clearing, a store from another secret, history apps (`history`); name sanitising, path containment, no overwrite, the writer's resume offsets, folder expansion (`files`); settings (`storage::features`).
- 0.4.0 tests: `--test addresses` (paired devices' addresses and their event rate limit), `--test discovery` gained `nearby_list_is_stable` and checks in two existing tests (see [Changes in 0.4.0](#changes-in-040)), `--test phase2` `files_links_and_ring` gained the repeat, `transfers_cleared` and `TransferItemObserver` checks; `vendor/swarm-discovery` has a unit test of the peer grace period (`cargo test -p swarm-discovery --lib`).
- 0.6.0 unit tests: the store's `Tx` and batches (a failing batch writes nothing), time order and the `(time, key)` cursor, per-group figures, sink retention sparing the own source, the `flags` migration of a 0.4.0 store and an older core writing to the new file, the activity table (encrypted, newest first, paging, pruning, IDs that keep increasing); synced collections (a new `seq` only for a change, tombstones, the sink applying by `seq` and advancing its position, frames); SMS (idempotent upserts, unread counts per thread, the wire form and limits, the `present` rule, send requests moving forward and timing out, search past the recent messages); calls (`ring` once per call and the activity kinds, call log dedupe and order); media (picture checks, storage by hash and trimming to the newest, pacing to at most four a second with the newest last, session cleaning); network health (relay states, what counts as a change); the duplicate rule; the Wi-Fi name in the status; capability roles with a 0.4.0 peer; Android batch coalescing of media and calls; settings and the trust store's model.
- `cargo test -p axihub-core --test phase3`: four tests with real hubs in one process (local-network-only, private mDNS service). SMS across three hubs: an import of 3000 messages in 30 conversations on the phone (about 0.6 s here) reaching a connected sink live as a bulk change (nothing presented), a sink that connects later backfilling all 3000 (about 1.1 s), thread listing and paging, unread counts, a conversation paged by the cursor, search by text and name, SIMs, a new message presented live, the duplicate rule (and its absence when `sms` is off), sending through the phone (sent with its message ID, and refused with the phone's reason, both in the activity), marking read, a sink that was away catching up with a new message, a read change and a deletion, clearing and refilling, conversations readable while the phone is away, `unreachable` sends. Calls: ringing once, the dialler notification not presented, answered by request, a refusal with the phone's reason, a request timing out after 10 s, dialling, the activity kinds (incoming, answered, missed), the call log (deduplicated, newest first, search, cursor, removal), calls ending when the phone disconnects. Media: a picture asked for once, sent, fetched by the sink and identical; commands and volume; both directions; thirty changes paced to a few with the newest last; an empty state when the source disconnects. Gaps: the model, network health, the clipboard per device, a source's apps listed and changed from afar and refused when not allowed, activity (a shell's own entry, kinds, never content, paging, kept across a restart, clearing).
- 0.6.0 part B unit tests: storage paths (`..`, absolute paths, drive letters, UNC, alternate data streams, device names such as `CON`, trailing dots), containment after canonicalisation with symbolic links and (on Windows) junctions pointing outside, uploads that never overwrite and leave no part file on abort, listings paged with folders first, thumbnails (bounded size, a PNG whose header claims 60000 x 60000 pixels refused); screen packet queue (dropping to the next key frame when behind, config packets kept, audio dropped while behind), the bitrate rule, input cleaning, the request's limits; settings for shared folders; call details with seconds.
- `cargo test -p axihub-core --test phase3b`: five tests with real hubs. Storage: roots and listings with paging, a thumbnail made and then served from the cache, a copy of a folder (`origin: storage`) byte-identical, quick-look open, an upload with `send_files_to` that gets a new name instead of overwriting, `..` and absolute paths refused, the capability gone when the provider has no roots and back when it has, an unpaired device and a switched-off capability refused. Screen: accept with the first frame (64 ms here), decline, busy, no answer (shortened timeout), stop by the viewer, end by the source, connection loss with its grace, a slow viewer causing a drop, a key-frame request and the bitrate going down then up again, input in order with `t_ms`, `source_changed`. Activity `disconnected` after a shortened grace. SMS `keep_days` pruning end to end and `SmsThread.match`. A phone's messaging and dialler apps: unknown at first, reported to the sink (and to the phone's own shell) with `phone_apps_changed`, hidden while `sms` or `calls` is off for the phone and back when on, cleared on the phone, kept while it is away, gone after unpairing.
- `cargo test -p axihub-core --test two_hubs`: two hubs in one process, local-network-only: code pairing (A initiates) with `expires_at`, `list_pairing_sessions` and `get_pairing_open`, automatic connection with one session per side, hello and capabilities, own status in `SelfInfo`, nearby `paired`/`platform`, status and its 30 s window, ping, capability switches, unpair with `pair.revoke`, token pairing (B initiates, single use), restart and automatic reconnect, rename, unpair the other way, refusal while pairing is closed, decline, cancel from each side. Set `AXIHUB_TEST_LOG=1` and add `-- --nocapture` to print both hubs' logs.
