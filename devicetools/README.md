# axihub-devicetools

The device-tools library for AxiHub phase 3: view and control an Android device from a computer
with a bundled, checksum-verified scrcpy and adb. A Rust library (`axihub_devicetools`) plus a
small command-line front end (`axihub-dt`) for testing it by hand.

It is a standalone Cargo project (its own `[workspace]`), so it builds on its own and does not
touch the repository's root workspace. The desktop app will depend on it by path.

```powershell
cd devicetools
cargo build
cargo clippy --all-targets
cargo test
```

## What it does

| Area | Module | Summary |
|---|---|---|
| Tool bundle | `bundle` | Downloads the pinned scrcpy release, checks it against a SHA-256 written in the code, unpacks it, reuses a valid existing bundle. |
| adb server | `adb` | Starts the server detached with no inherited handles, a timeout on every call, never kills a server it did not start unless told to. |
| Devices | `devices` | List (USB and wireless) with model, Android version, API level; watch for changes; discover wireless-debugging services; pair; connect; clear problem messages. |
| Identity | `identity` | Reads the AxiHub device ID from the app's file; falls back to matching by IP address. |
| Mirror sessions | `session` | Start/stop a scrcpy window with every option, events, end reasons, input-mode switching that keeps the window in place. |
| Embedded sessions | `embed` | No viewer: push and start `scrcpy-server` over adb, read the encoded video (and optionally audio), typed control (touch, mouse, keys, text, system buttons, rotation, clipboard, screen power) in touch or HID mouse mode, lifecycle, clean shutdown. See [Embedded sessions](#embedded-sessions-030). |
| Clipboard worker | `worker` | Start, stop, status of the app's `axihub-worker` shell process. |
| Wireless debugging | `wireless` | Read whether it is on; try the `WRITE_SECURE_SETTINGS` grant and explain the ColorOS refusal. |

## Where tools are stored

The caller chooses. `ensure_bundle(base_dir, ...)` puts everything under `base_dir`:

```
<base_dir>/scrcpy-v5.0.1-win64/      adb.exe, scrcpy.exe, scrcpy-server, DLLs, axihub-bundle.json
<base_dir>/.downloads/               the archive while downloading; deleted afterwards
```

`axihub-bundle.json` records the pinned version, the archive's SHA-256 and the size and SHA-256
of every extracted file. "Valid bundle" means all of those still match, so a damaged or edited
install is replaced rather than trusted. Nothing is written outside `base_dir`.

The CLI's default `base_dir` is `%LOCALAPPDATA%\AxiHub\devicetools` (Windows) or
`$XDG_DATA_HOME/axihub/devicetools` (Linux). The desktop app should use its own app-data directory.

Pinned release: **scrcpy v5.0.1** (the same release, and the same `adb.exe`, version 37.0.1, as
the S3 spike). Archive checksums are constants in `bundle.rs`:

| Platform | Archive | SHA-256 | Status |
|---|---|---|---|
| Windows x86-64 | `scrcpy-win64-v5.0.1.zip` | `b12a2c4e...6227a5` | verified here |
| Linux x86-64 | `scrcpy-linux-x86_64-v5.0.1.tar.gz` | `9f969d30...fd6e` | **unverified**: hash re-computed on a downloaded tarball, but the bundle was never unpacked and run on Linux |

The checksum is never fetched with the download. A tampered or corrupted file is rejected, the
partial file deleted, and nothing is installed.

## Library API in brief

Everything is `async` (Tokio), all data types derive `Serialize` + `Deserialize`, errors serialise
as `{ "kind", "message" }`, and **the library never prints**. Progress and changes arrive through
channels.

```rust
use axihub_devicetools::*;
use std::time::Duration;

// 1. Tools. Progress events through a channel.
let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<BundleEvent>();
let bundle = ensure_bundle(&app_data_dir, FetchOptions::default(), Some(tx)).await?;

// 2. adb. One handle for everything; cheap to clone.
let adb = Adb::new(bundle, AdbOptions::default());   // port 5037, never replaces a foreign server
let st = adb.ensure_server().await?;                  // optional: every call does this itself
// st.started: this call launched the server (st.replaced: it stopped a mismatched one first);
// false when it found one running. No probing first, so no race.

// 3. Devices.
let devices = adb.list_devices().await?;              // Vec<DeviceInfo>; properties reused for 30 s
let fresh = adb.list_devices_fresh().await?;          // ... or read again now
let cheap = adb.list_devices_basic().await?;          // serial and state only, no shell calls
let one = adb.device_details(cheap[0].clone()).await; // properties of one device (public)
let mut watcher = adb.watch_devices(Duration::from_secs(1));    // restarts a dead server, says so
let mut quiet = adb.watch_devices_with(WatchOptions { interval: Duration::from_secs(1), restart_server: false });
while let Some(event) = watcher.next().await {
    /* Added | Changed | Removed | Error | ServerStarted | ServerStopped */
}
let services = adb.discover_wireless().await?;        // adb's own mDNS
adb.pair("10.0.0.27:40111", "123456").await?;
adb.connect("10.0.0.27:37013").await?;

// 4. Identity (file first, then IP address from what the app already knows).
let mut devices = adb.list_devices().await?;
adb.resolve_identities(&mut devices, &known_devices).await;  // fills device.axihub

// 5. Mirror.
let mut opts = MirrorOptions::new(&devices[0].serial);
opts.input_mode = InputMode::Touch;       // or Mouse
opts.audio = true; opts.turn_screen_off = false; opts.stay_awake = false;
opts.window_title = Some("AxiHub - Tablet".into());
opts.window = Some(WindowGeometry { x: 100, y: 80, width: 400, height: 860 });
opts.virtual_display = None;              // or Some(VirtualDisplay::app("com.android.settings"))
let (session, mut events) = adb.mirror().start(opts).await?;
session.wait_for_window(Duration::from_secs(20)).await?;
let report = session.switch_input_mode(InputMode::Mouse).await?;   // SwitchReport with timings
let mut again = opts.clone(); again.audio = false;
let report = session.restart_with(again).await?;   // other options, same window, overlap where safe
session.bring_to_front();                 // raise and focus the window (Windows); false if it cannot
let end = session.stop().await;           // SessionEnd { reason, message, issues }

// 6. Worker, 7. wireless debugging.
adb.worker_status(serial).await?; adb.worker_start(serial).await?; adb.worker_stop(serial).await?;
adb.wireless_debugging_state(serial).await?;      // Enabled | Disabled | Unsupported(why) | Unknown(why)
adb.grant_write_secure_settings(serial).await?;   // GrantOutcome::NeedsDeveloperOption { message } on ColorOS
```

`WirelessService`, `ServiceKind`, `ScrcpyIssue`, `IssueSeverity` and `SessionStatus` are re-exported at the crate root (0.2.0).

Session events (`SessionEvent`): `Started`, `WindowOpened`, `Log`, `Issue` (a readable `ScrcpyIssue`
with severity, message and hint), `SwitchStarted`, `SwitchFinished`, `SwitchFailed`, `Ended`.
`EndReason`: `StoppedByCaller`, `WindowClosed`, `DeviceDisconnected`, `StartFailed`, `Crashed`,
`Killed`, `SwitchFailed`. `SessionHandle::status()` gives the current phase, mode and window state;
subscribe before or right after `start` (the receiver returned by `start` sees every event).

**Dropping the last `SessionHandle` stops the session**, so a session cannot be forgotten.

### Device states and what the user should do

`DeviceInfo::problem` (and the matching `Error::DeviceNotReady`) carries a summary and an action for
`Unauthorized`, `Offline`, `NoPermissions` and other states, worded differently for USB and
wireless: for example an unauthorised USB device says to accept the "Allow USB debugging?" prompt,
an unauthorised wireless one says to pair again with a code.

### Identity

`read_identity` reads `/sdcard/Android/data/dev.axihub/files/axihub-device.json`
(`{"device_id":"<64 hex>","name":"...","app_version":"..."}`). The `IdentityStatus` says why there
is none: `AppNotInstalled`, `FileMissing` (app installed, file not written yet), `Unreadable`,
`Invalid`. When the caller passes `KnownDevice { device_id, addresses }` entries, a device without
a file is matched by IP address; an address claimed by two different known devices matches nothing.
The adb shell user can read `/sdcard/Android/data/` on both test devices (listed it on Android 12
and 16), so the file route works without the app being involved.

## How the desktop app should embed it

- Depend on it by path with `default-features = false` (leaves out the CLI and the fake-tools test
  helper): `axihub-devicetools = { path = "../devicetools", default-features = false }`. It uses
  `reqwest` with rustls, `tokio`, `serde`, `zip`, `tar`/`flate2`, `sha2` and (Windows) `windows-sys`.
- Create one `Adb` for the app and share it (clone). Hold `SessionHandle`s in app state; forward
  `SessionEvent`s and `DeviceEvent`s to the UI as they are (they serialise).
- Choose the adb server port deliberately. The default 5037 attaches to a server the user may
  already run (same-protocol servers are used as they are, which is also how the phone and tablet
  stayed connected during testing). `AdbOptions::port = 5038` (or any other) gives AxiHub its own
  server and avoids all sharing questions.
- Surface `Error::ServerVersionMismatch` to the user: another adb with a different protocol version
  is running and was left alone. Offer "use a separate adb port" or, only with the user's consent,
  `MismatchPolicy::Replace`.
- Where the PC's USB driver for a device is wrong (the phone on the user's PC), the device will not
  appear over USB at all; fall back to wireless debugging (`discover_wireless`, `pair`, `connect`).
- Call `resolve_identities` after `list_devices`/on `Added` events to attach the AxiHub device ID.
- The library's process-wide spawn lock only covers processes the library starts. Processes the
  host starts at the same moment on other threads are the host's concern.

## What the Android app must do

- Write `axihub-device.json` to `Context.getExternalFilesDir(null)` (that is
  `/sdcard/Android/data/dev.axihub/files/`) with the three fields above, at least on every start and
  whenever the name changes. Until it does, devices report `FileMissing` and only the IP fallback
  can identify them. On both test devices that directory does not exist yet.
- Ship `dev.axihub.worker.WorkerMain` in the APK (a `main` entry point run by `app_process`) and
  name its process `axihub-worker` (`--nice-name`); the library's "running" test is that process
  name. Without the class, `worker_start` returns `DidNotStart` with the app version in the message
  rather than failing.
- Declare `android.permission.WRITE_SECURE_SETTINGS` in the manifest, otherwise
  `grant_write_secure_settings` returns `PermissionNotDeclared`.
- On ColorOS the grant is refused until the user turns on Developer options > "Disable permission
  monitoring". The library returns `NeedsDeveloperOption` with that wording; the app/desktop UI
  should show it. The grant itself was **not** attempted on the real devices (see verification).

## Embedded sessions (0.3.0)

An app that draws the device's screen itself (AxiHub's own window) uses `embed` instead of
`session`: no scrcpy window is opened. The library starts scrcpy's own server on the device and
hands out the stream and a control channel.

```rust
use axihub_devicetools::embed::{EmbedOptions, EmbedEvent, VideoItem, TouchAction, keycodes};
use axihub_devicetools::embed::protocol::{Position, CopyKey, hid_buttons, hid_mods};

let mut opts = EmbedOptions::new(serial);        // full profile: 1920 px, 60 fps, 8 Mbit/s, wakes the screen
// EmbedOptions::preview(serial)                  // thumbnails: 480 px, 15 fps, 0.8 Mbit/s, does not wake the device
opts.input_mode = InputMode::Touch;               // or Mouse (HID mouse and keyboard on the device)
opts.turn_screen_off = false;                     // turn the device's display off once streaming
let session = adb.embed().start(opts).await?;     // returns at once; push, tunnel and start run in the background
let mut events = session.subscribe();             // Starting{step}, Ready, FirstFrame, Resized, InputMode, ScreenPower, DeviceScreen{awake}, Clipboard, Log, Issue, Ended
let mut video = session.take_video().unwrap();    // mpsc::Receiver<VideoItem>
let info = session.wait_ready(Duration::from_secs(15)).await?;   // device name, codec, tunnel used
while let Some(item) = video.recv().await {
    match item {
        VideoItem::Session { width, height, .. } => { /* new size: first, then after every rotation */ }
        VideoItem::Packet(p) => { /* p.config (SPS/PPS), p.key_frame, p.pts_us, p.data (Annex B), p.received_unix_ms, p.seq */ }
    }
}
let c = session.control();                        // cheap clone; methods return at once
c.touch(TouchAction::Down, 0, Position { x, y, frame_width: w, frame_height: h }, 1.0)?;   // also Move, Up, Cancel; pointer ids tell fingers apart
c.scroll(pos, 0.0, -1.0)?;  c.key(KeyAction::Down, keycodes::ENTER, 0, 0)?;  c.text("hello")?;
c.back()?; c.home()?; c.app_switch()?; c.power()?; c.volume_up()?; c.rotate()?;
c.set_screen_power(false)?;                       // display off, still mirroring; the server turns it on again at the end
c.set_clipboard("text", false).await?;            // waits for the device's acknowledgement
let text = c.get_clipboard(CopyKey::None).await?;
c.set_input_mode(InputMode::Mouse)?;              // instant: creates the HID devices; Touch removes them
c.hid_mouse_move(hid_buttons::LEFT, dx, dy)?; c.hid_mouse_scroll(0, 0.0, 1.0)?; c.hid_keyboard(hid_mods::LEFT_SHIFT, &[0x04])?;
c.request_key_frame()?;                           // a fresh configuration and key frame (for a decoder that joins late)
let end = session.stop().await;                   // EmbedEnd { reason, message, issues, stats }
let left = session.leftovers().await?;            // diagnostics: server process, forward, reverse, server file
```

**What a decoder gets.** The device's encoder output as it is: H.264 (the default; H.265, AV1,
VP8, VP9 are selectable) in Annex B, a configuration packet before the first frame and after every
size change, key-frame flags, presentation timestamps in microseconds from the start of the
capture, a sequence number (gaps show drops) and the time the packet was read. A size change
(rotation, folding) arrives in order in the stream as `VideoItem::Session`, followed by a new
configuration and a key frame. When the consumer falls behind (the queue, 120 items by default,
is full), packets are dropped until the next key frame and a key frame is requested, so the
stream never resumes with a frame that depends on a dropped one. A consumer that takes the stream
late gets the stream from the start of the queue and a key frame is requested;
`current_stream_head()` returns the last size and configuration for one that joins a running
stream (the desktop shell uses it for every new viewer).

**Input modes.** Touch: pointer events are injected as fingers (multi-touch with pointer ids and
pressure; `Control::mouse` injects as a mouse with hover and buttons when wanted) and keys as
Android key events. Mouse: a HID mouse (relative motion, 5 buttons, wheel, horizontal pan) and a
HID boot keyboard are created on the device through scrcpy's UHID messages; the device shows a
pointer and text selection works as on a computer. Unlike the viewer session, switching modes
does not restart anything: it creates or removes the HID devices (releasing anything held first).

**Lifecycle and end reasons.** `Starting { step: pushing | tunnel | launching | connecting }`,
`Ready`, `FirstFrame`, then `Ended(EmbedEnd)` with `stopped_by_caller`, `start_failed` (with the
device's own words when it printed an error, for example a version mismatch), `device_disconnected`
(adb lost the device), `server_exited` (the server stopped by itself; its last error is in the
message, for example an encoder failure) or `connection_lost`. Dropping the last
`EmbeddedSession` clone stops the session; `Control` clones do not keep it alive.

**How it works, and why it coexists with viewer sessions.**

1. The adb server is used through its own socket protocol (`embed/adbwire.rs`), not by running
   `adb`: opening `host:transport:<serial>` doubles as the online check (unauthorised, offline and
   missing devices give the usual errors), `sync:` pushes the server, `shell:` starts it, and
   `reverse:` / `host-serial:...:forward` make the tunnel. On Windows each `adb.exe` run costs tens
   of milliseconds and holds the spawn lock; over the socket the whole start is a few round trips,
   and the server's shell lives exactly as long as a socket the library owns.
2. Each session has its own random 31-bit id (`scid`), its own socket name on the device
   (`scrcpy_<scid>`) and its own server file (`/data/local/tmp/axihub-scrcpy-<scid>.jar`). scrcpy's
   viewer uses `scrcpy-server.jar` and its own id, so an embedded session and a pop-out viewer
   window (or two embedded sessions in different profiles) never touch each other's files or
   sockets. scrcpy's clean-up process deletes the file as soon as the server runs.
3. The tunnel is reverse (the computer listens on 127.0.0.1, the device connects; no polling),
   falling back to forward (the computer connects; the server's dummy byte tells a real
   connection from adb accepting for nothing) when the device refuses reverse. It is removed as
   soon as the sockets are connected, so no adb forward or reverse outlives the start.
4. The server command line is scrcpy's (`app_process / com.genymobile.scrcpy.Server 5.0.1
   scid=... log_level=info video_codec=h264 max_size=... max_fps=... video_bit_rate=... audio=false
   clipboard_autosync=false ...`, see `build_server_command`). Its version must equal the
   bundle's; the library takes it from the bundle (`v5.0.1`).
5. Stopping closes the sockets; scrcpy's server exits by itself when they close. If it is still
   there after `stop_grace` (1.5 s), the library kills exactly that server: `pkill -f
   'scid=[x]xxxxxxx'` (the bracket keeps the pattern from matching the shell running it). A
   leftover server file is removed. `leftovers()` checks all of this afterwards.

The protocol (`embed/protocol.rs`) follows scrcpy's `doc/develop.md` and its sources at v5.0.1:
12-byte session and media headers (session flag, configuration flag, key-frame flag, 61-bit PTS,
size), the 64-byte device name, codec ids, control messages (all 22 types; touch, scroll, keys,
text, back or screen on, panels, clipboard get and set, display power, rotation, UHID create,
input and destroy, start app, reset video, resize display) and device messages (clipboard,
clipboard acknowledgement, UHID output). The protocol is internal to scrcpy and changes between
releases; the module matches the pinned server only.

**Options.** `profile` (`max_size`, `max_fps`, `video_bit_rate`), `video_codec`, `video_encoder`,
`audio` (off by default; the packets are then available from `take_audio()`), `control`,
`input_mode`, `turn_screen_off`, `stay_awake` (changes a global setting for the session, restored
by scrcpy), `power_on` (wake the screen at start; off in the preview profile), `power_off_on_close`,
`clipboard_autosync` (off: AxiHub syncs clipboards itself, and with it on `get_clipboard` only
answers COPY/CUT requests), `display_id`, `tunnel`, `server_args` (extra `key=value`),
`video_queue`, `server_version`. Timeouts in `EmbedConfig` (connect 15 s, stop grace 1.5 s, adb
round trip 10 s).

**Command line.** `axihub-dt embed SERIAL [--preview] [--duration S] [--forward] [--no-power-on]
[--volume-test] [--swipe-test] [--screen-off-test] [--mouse-test] [--clipboard-get-test]
[--max-size N --max-fps F --bit-rate B]` streams without decoding, prints time to ready and to the
first frame, frame rate and bit rate over the window, the optional input tests (each timed from
the input to the next frame received), the end and the leftovers check. Serials and device names
are left out of its report.

**Fake device.** `axihub-fake-device --port N --serial S --portrait FILE [--landscape FILE]
[--fps F]` (feature `fake-tools`) is a fake adb server with one device whose fake scrcpy server
streams real H.264 elementary streams (for example from ffmpeg's `testsrc2` with `-bf 0 -f h264`)
in a loop, switches to the landscape file on `RotateDevice`, restarts at the key frame on
`ResetVideo`, answers clipboard requests, and prints every control message as JSON. The desktop
app can be pointed at it in debug builds to test live screens without a phone.

## Changes in 0.3.0

- **`embed`: embedded sessions** (above), with `embed::protocol` (scrcpy 5.0.1 wire formats, HID
  report descriptors and reports) and `embed::keycodes`. Root re-exports: `Embed`, `EmbedOptions`,
  `EmbeddedSession`, `Control`, `EmbedEvent`, `EmbedEnd`, `EmbedEndReason`, `EmbedStats`,
  `EmbedStatus`, `EmbedPhase`, `StreamProfile`, `StreamInfo`, `TunnelMode`, `TouchAction`,
  `VideoItem`, `VideoPacket`, `AudioPacket`, `Leftovers`, `StartStep`, `EmbedConfig`.
- `axihub-dt embed` and the `axihub-fake-device` test helper.
- From the real devices: device serials containing a space (a re-advertised wireless-debugging
  service, `name (2)`) are parsed whole; two entries of one wireless service are merged (newest
  preferred; one that does not answer is folded into the one that does); embedded sessions report
  whether the device's screen is on (`device_awake`, `EmbedEvent::DeviceScreen`).
- New dependency: `bytes` (already one of tokio's), so packets reach several consumers without copies.

## Changes in 0.2.0

Requests from the desktop app. **All of them were tested against the fake adb and scrcpy only** (nothing was run against the user's devices or real scrcpy windows; see [Verified](#verified-and-where)).

1. **`ensure_server` says what it did.** `ServerStatus` gained `started` (this call launched the server, or replaced a mismatched one) and `replaced` (the one it stopped had another protocol version). They are false when the call found a server running and always false from `server_status()`. The desktop can drop its probe-first step. One caveat: a server another program starts in the same instant can still be reported as started by this call (adb's own `start-server` is then a no-op).
2. **`watch_devices` and listing.**
   - `watch_devices_with(WatchOptions { interval, restart_server })`; `watch_devices(interval)` keeps the old behaviour (`restart_server: true`). With `restart_server: false` the watcher never starts, replaces or kills a server: it asks the server's socket for the device list directly (`host:devices-l`), reports `ServerStopped` once per outage followed by `Removed` for every known device, reports a mismatched server as an `Error` and leaves it alone even under `MismatchPolicy::Replace`, and picks the devices up again (`Added`) when someone else starts a server.
   - Whenever a watcher with `restart_server: true` starts the server it emits `ServerStarted { port, replaced }`, which can be its very first event (`Added` events follow). `DeviceEvent` gained `ServerStarted` and `ServerStopped`; a `match` on it needs arms or a wildcard.
   - `device_details(DeviceInfo) -> DeviceInfo` is public: one shell round trip for model, Android version, API level, hardware serial, addresses, HarmonyOS and wireless support.
   - `list_devices()` no longer asks every online device on every call. A device's properties are kept for `AdbOptions::details_ttl` (30 s by default; zero asks every time) while it stays online; going offline or disappearing drops the entry at once. `list_devices_fresh()` reads them again, `list_devices_basic()` (already there) reads none. A watcher keeps a device's properties for as long as it stays online, as before.
3. **`SessionHandle::restart_with(MirrorOptions)`** restarts with changed options (audio, screen off, stay awake, title, virtual display, input mode, extra arguments) through the input-mode switch machinery: the live window's position and size are measured and passed to the new scrcpy, the old window stays until the new one is up, and `SwitchReport`/`SessionEvent::Switch*` report it as before. `Auto` overlaps only when neither the old nor the new options turn the screen off, keep the device awake or use a virtual display (else sequential). A failed overlapped restart leaves the old session running and returns the error; a failed sequential one ends the session (`EndReason::SwitchFailed`, "Restarting the session failed ..."). The serial must be the session's (`InvalidArgument` otherwise). Unlike `switch_input_mode`, restarting into the mode it is already in is allowed. The new options become the session's, so a later `switch_input_mode` keeps them. **`SessionHandle::bring_to_front() -> bool`** restores a minimised window, raises it and focuses it (`WindowProbe::bring_to_front`, default `false`, so existing probes compile; Windows implementation: `ShowWindow(SW_RESTORE)`, `SetForegroundWindow`, and when Windows refuses, a retry with the calling thread attached to the foreground thread's input queue). It returns false when there is no window yet, the session ended, or the platform cannot (Linux: not implemented). The Windows code compiles but **was never run against a real window**.
4. **HarmonyOS and unsupported wireless debugging.** `DeviceInfo` gained `harmonyos: bool` and `wireless_debugging: WirelessSupport` (`supported`, `unsupported` with a reason, `unknown`), both filled by `device_details` from the properties it already reads (no extra round trip) and false/`unknown` for a device whose properties were not read. HarmonyOS is `hw_sc.build.platform.version` set and non-empty, unless `hw_sc.build.os.enable` is present and `false` (**an unverified guard** meant to keep EMUI, Huawei's Android skin, which may carry the first property too, from being taken for HarmonyOS; if it is wrong for a real HarmonyOS device, that device is reported as Android and the old "off" answer returns). Unsupported means HarmonyOS, or an API level below 30 (wireless debugging came with Android 11); API 30 or newer and not HarmonyOS is `supported`. `WirelessDebugging` gained `Unsupported(reason)`, and `wireless_debugging_state` returns it for those devices instead of `Disabled`. **Everything here reads; nothing writes to the device.** The field observation that writing `adb_wifi_enabled` has no effect on HarmonyOS is exactly the kind of test that would change the device, so it is not used: the decision rests on the property and the API level only.
5. **`DeviceNotReady` reads correctly.** `require_online` and `wait_for_online` put the problem's summary sentence into `state`, giving "device X is The device has not authorised this computer.. ...". `state` is now a short phrase (`DeviceState::label()`: `unauthorised`, `offline`, `not accessible (no permissions)`, `in 'recovery' mode`) and the action follows: "device X is unauthorised. Unlock the device and tap Allow ...". The variant's fields are unchanged.
6. **`MirrorOptions::icon_dir`** (added for the desktop's mirror-window icon, after the list above was agreed): a folder passed to scrcpy as `SCRCPY_ICON_DIR`, which scrcpy 5.0.1 documents as "Path to the icon directory" (the older `SCRCPY_ICON_PATH` is gone). scrcpy loads `scrcpy.png` (the window icon) and `disconnected.png` from it; the caller makes the folder. `None` keeps scrcpy's own icons. It is part of the options `restart_with` takes. Tested against the fake scrcpy (it reports the variable it started with); not seen on a real window.
7. **Root re-exports**: `WirelessService`, `ServiceKind`, `ScrcpyIssue`, `IssueSeverity`, `SessionStatus` (and `WatchOptions`, `WirelessSupport`).

The command-line tool follows: `axihub-dt watch --no-restart`, `server start` says whether it started the server, `devices` shows HarmonyOS and unsupported wireless debugging.

## Defects from the device session, and how they are fixed

1. **Hang when the launcher had to start the adb server.** The adb daemon inherited the launcher's
   output pipes, so reading them never reached end-of-file. Now: before any adb command the library
   checks the server with a raw socket query and, if needed, starts it itself with `CreateProcessW`,
   `bInheritHandles = FALSE`, no console, own process group (Rust's `Command` cannot do that: it
   always inherits every inheritable handle). Command output is read with a grace period after the
   process exits, never until EOF, as a second line of defence. Tests:
   `starting_the_server_does_not_hang_when_the_daemon_inherits_stdio`,
   `a_command_that_starts_the_server_itself_still_returns`,
   `the_adb_server_does_not_inherit_the_hosts_handles` (Windows: makes an inheritable pipe, starts
   the server, expects end-of-file at once), and
   `the_spikes_approach_does_hang_on_the_fake`, which proves the fake reproduces the defect. I also
   broke the fix on purpose (`bInheritHandles = TRUE`) and confirmed the handle test fails.
2. **scrcpy outliving a killed launcher.** scrcpy is put in a Windows job object with
   `KILL_ON_JOB_CLOSE` (Linux: `PR_SET_PDEATHSIG`), so the OS kills it when the host process dies for
   any reason. Test `killing_the_host_process_does_not_orphan_scrcpy` hard-kills a real host process
   (the CLI) and checks the fake scrcpy is gone; with the job object disabled it fails with "scrcpy
   was orphaned". Also done by hand with the real scrcpy and the real phone.

## Input-mode switch

`switch_input_mode` restarts scrcpy in the other mode (touch: `--keyboard=sdk --mouse=sdk`; mouse:
`--keyboard=uhid --mouse=uhid`) at the same window position and size. The window is measured live
(client area in physical pixels, per-monitor DPI aware on Windows) and passed back with
`--window-x/-y/-width/-height`; on the real devices the new window came up at exactly the same
geometry.

Two strategies (`SessionConfig::switch_strategy`, default `Auto`):

- **Overlap**: start the new scrcpy, close the old one when the new window is visible. No empty gap.
- **Sequential**: close the old one, then start the new one. Used by `Auto` whenever the session
  turns the device screen off, keeps it awake, or uses a virtual display, because the old process's
  clean-up would otherwise undo the new one's settings (an unverified reasoning about scrcpy's
  restore-on-exit behaviour, chosen to be safe).

Measured on the real devices on 2026-11-14 (debug build, one switch each, touch to mouse):

| Device | Strategy | New window visible | Old window gone | Total |
|---|---|---|---|---|
| OnePlus, wireless | Overlap | 654 ms | 934 ms | 934 ms |
| HUAWEI tablet, USB | Overlap | 778 ms | 867 ms | 867 ms |
| OnePlus, wireless | Sequential | 1551 ms | 249 ms | 1551 ms |

With Overlap the old window stays until the new one is up, so the screen is never empty;
Sequential leaves about 1.3 s with no window. First window after start was 1.0 to 1.4 s. scrcpy's
own start-up (push server, connect, first frame) is most of this; there is no faster in-place switch
in scrcpy, which fixes the input mode at start.

## Command line

```
axihub-dt [--tools-dir DIR | --use-dir DIR] [--adb-port N] [--replace-server] [--json] <command>

fetch [--force] [--url-override URL]     download, verify, unpack (or reuse)
status                                   bundle and adb server
server start|stop                        adb server on the chosen port
devices [--identities] [--known FILE]    list with details (and AxiHub IDs)
watch [--interval-ms N]                  print device changes
discover                                 wireless-debugging services
pair HOST:PORT CODE                      pair with a code
connect HOST:PORT
identity SERIAL                          read the AxiHub identity file
mirror SERIAL [--mouse] [--no-audio] [--screen-off] [--stay-awake] [--title T]
              [--window X,Y,WxH] [--app PKG [--display-size WxH[/DPI]]]
              [--duration S] [--switch-after S --switch-count N]
              [--switch-strategy auto|overlap|sequential] [--arg SCRCPY_ARG]
worker start|stop|status SERIAL
wireless-state SERIAL
grant SERIAL                             WRITE_SECURE_SETTINGS grant (changes the device)
```

`--use-dir` uses an unpacked scrcpy folder as it is, with no checksum check (used by tests).

## Tests

`cargo test` runs 135 tests (92 before 0.3.0).

New in 0.3.0, for embedded sessions:

- Unit tests (`embed::protocol`, `embed::adbwire`, `embed`): session and media headers (layout,
  flags, 61-bit timestamps), reading a stream across any split and rejecting oversized packets,
  bad sizes and session headers on audio, the device name field, device messages parsed one byte
  at a time, every control message's bytes (the touch, scroll, key, text, clipboard and UHID cases
  use the same values as scrcpy's own serialisation tests, so the expected bytes can be compared
  with theirs), text cut at a character boundary, fixed-point conversions, splitting a control
  byte stream, HID mouse reports (motion over 127 split into steps) and keyboard reports (roll-over,
  out-of-range usages), the report descriptors, shell quoting, transport errors mapped to device
  errors, the server command line for every option, ids, and the version taken from the bundle.
- `tests/embed.rs`, 15 end-to-end tests against an in-process fake adb server and fake scrcpy
  server: a whole session (stream order, options on the command line, tunnel removed once
  connected, every control method's bytes on the device side, both input modes, clipboard set
  with acknowledgement and get, events, stop with no process, tunnel or file left, and no kill
  needed), the fallback to a forward tunnel, reverse-only failing cleanly, a rotation arriving in
  order, an encoder failure ending as `server_exited` with the device's message, a device
  disappearing as `device_disconnected`, an unknown device, a version mismatch reported in the
  device's words, a slow consumer losing frames only until a key frame (and a key frame being
  requested), a server that ignores the close killed by its id while a second session on the same
  device carries on, dropping the last handle, a late consumer getting a fresh key frame, a server
  that never connects timing out and being removed, stopping during the start, and audio.

Before 0.3.0:

- Unit tests: parsers against output captured from the real devices (`tests/fixtures`) and edge
  cases, the session state machine (every transition and end reason), scrcpy argument building,
  bundle install/detect/tamper/corruption (including a local HTTP server serving a corrupted
  archive), issue classification, identity parsing and IP matching, grant-output classification
  (including the exact ColorOS error), argument quoting.
- Integration tests against a **fake adb and fake scrcpy** (`src/bin/fake_tools.rs`, copied to
  `adb(.exe)`/`scrcpy(.exe)` in a temp directory): the fake adb runs a real server process that
  answers `host:version`, starts it with inherited stdio like real adb does, and kills a server
  of another protocol version like real adb does. Covers server start, version mismatch (left alone
  / replaced on request), device listing, unauthorised/offline/missing devices, discovery, pairing,
  connecting, the watcher, identity (file, every failure, IP fallback), the worker (with and
  without the worker class in the app), the secure-settings grant (granted, ColorOS refusal, not
  declared, not installed), wireless-debugging state, and sessions (options, stop polite and
  forced, drop-to-stop, end reasons, issues, mode switching in both strategies, failed switches,
  stop during a switch, orphan protection), and, new in 0.2.0: `ensure_server`'s started/replaced
  flags, the details cache (counting the fake's `getprop` calls), HarmonyOS and wireless support
  for a normal phone, a HarmonyOS tablet and an Android 10 phone, the corrected `DeviceNotReady`
  wording, watchers that may and may not restart the server (including one that must leave a
  mismatched server alone under the Replace policy), `restart_with` (overlap, sequential,
  failures, validation, options kept by a later switch) and `bring_to_front`.

Under heavy machine load (100 % CPU from other programs) these tests can time out: the fake adb is
a real process, and the library probes the server socket with 500 ms and 2 s limits. They passed
three full runs in a row on an idle machine and failed intermittently while the CPU was saturated
(old and new tests alike).

## Verified, and where

| What | How | Status |
|---|---|---|
| Fetch + checksum + unpack of the pinned Windows bundle | Real download into a scratch directory | Verified (Windows) |
| Reuse of an existing bundle | Second `fetch` run: no download, 0.6 s | Verified (Windows) |
| Corrupted download rejected | Real archive with one byte flipped, served locally; real pinned hash; exit 1, nothing installed, archive deleted | Verified (Windows) |
| adb server start, detached, under a pipe | Real bundled adb on a spare port, output piped: starts in about 3.5 s (adb's own start takes about 2 s), no hang | Verified (Windows) |
| Attach to an already running server of the same protocol | Real: the spike's adb 37.0.1 server on 5037, left running and untouched | Verified (Windows) |
| Different-protocol server left alone / replaced | Fake adb only | Verified against the fake only |
| Device listing, model, Android version, API level, addresses | Real phone (wireless) and tablet (USB) | Verified |
| Same phone seen twice (mDNS name and `ip:port`) merged | Real, on a second adb server | Verified |
| Wireless discovery | Real `adb mdns services` | Verified (listing); `pair` and `connect` by address: `connect` verified on the real phone, `pair` against the fake only |
| Device watch | Real, initial `Added` events for both devices; add/change/remove against the fake | Partly verified |
| AxiHub identity file | Real read on both devices: `FileMissing` (app installed, no file yet). File content, invalid content, IP fallback: fake only | Partly verified |
| Mirror, window position, stop, input-mode switch | Real phone (wireless) and tablet (USB), a few seconds each, one switch each, no input sent | Verified (Windows) |
| Non-default adb port with real scrcpy | Real, phone mirrored through an adb server on port 5099 | Verified |
| Capture error on the tablet shown as a warning | Real: the HarmonyOS `Capture/encoding error` came through as a readable warning, session continued | Verified |
| No orphaned scrcpy when the host is killed | Real scrcpy and real phone, host process force-killed; also the integration test | Verified (Windows) |
| Worker status | Real, both devices: `not_running` | Verified |
| Worker start / stop | Fake only (not run on the real devices by instruction; the worker class may not exist yet) | Fake only |
| Wireless-debugging state | Real: phone `enabled`, tablet `disabled` | Verified |
| `WRITE_SECURE_SETTINGS` grant | Fake only (not attempted on real devices by instruction); the ColorOS error text is the one captured on the real phone | Fake only |
| Virtual-display mode, `--turn-screen-off`, `--stay-awake`, audio off, window title | Argument construction unit-tested; **not run** on a real device | Unverified on devices |
| 0.2.0: `ensure_server` started/replaced, watcher restart control and events, device-details cache, `restart_with`, `bring_to_front`, HarmonyOS and unsupported wireless debugging, the `DeviceNotReady` wording | Integration tests against the fake adb and scrcpy (a probe that records the raise request stands in for the window). Nothing was run against the user's devices, a real adb server or a real scrcpy window | Fake only |
| Windows `bring_to_front` | Compiles; no real window was raised | Unverified |
| HarmonyOS detection | The property `hw_sc.build.platform.version` as reported from the field; the `hw_sc.build.os.enable` guard is unverified; the fixtures hold invented values for both | Partly unverified |
| 0.3.0 embedded sessions: protocol, lifecycle, both tunnels, control, clean-up | The 15 fake-server tests above; and `axihub-dt embed` and the desktop app against `axihub-fake-device` streaming real H.264 from ffmpeg (30 fps 1080 x 2400, rotation, two viewers on one stream, leftovers clean) | Verified against fakes |
| 0.3.0 embedded sessions on real devices | Phone (wireless) and tablet (USB): start, stream, touch, keys, mouse mode, screen off/on, capture resets, sound, two devices at once, beside pop-out viewer windows, clean shutdown. See "Embedded sessions on the real devices" below | Verified (Windows); a wireless drop mid-session not seen |
| Linux x86-64 | `cargo check --target x86_64-unknown-linux-gnu` of the library compiles (with the download function stubbed out because `ring` needs a Linux C compiler). Nothing was run: bundle, adb start, orphan protection (`PR_SET_PDEATHSIG`), window handling | **Unverified** |
| Window geometry on Linux | Not implemented (no window API); the session falls back to the geometry it started with and to scrcpy's log line for "window open" | Unverified |

### Embedded sessions on the real devices

Run on 2026-11-14 with `axihub-dt embed` (the engine alone, no decoding) on the OnePlus phone
(Android 16, wireless debugging) and the HUAWEI tablet (HarmonyOS 4.3, Android 12, USB). Both were
locked; the phone was also in use by its owner part of the time (see "Input" below). The numbers
measured inside the desktop app (decoding, latency on the PC, CPU) are in the desktop README.

| | Phone, wireless | Tablet, USB |
|---|---|---|
| Ready (pushed, started, connected) | 0.43 to 0.86 s awake; 2.0 to 3.2 s when it had to wake from doze | 0.58 to 0.80 s |
| First frame | 0.56 to 1.3 s awake; 2.4 to 3.6 s from doze | 0.71 to 1.2 s |
| Full profile video | 872 x 1920 (the 1080 x 2376 screen scaled to 1920), H.264 High | 1920 x 1260 (landscape, scaled from 2800 x 1840), H.264 |
| Frame rate | Follows the content: 17 to 23 fps on the lock screen, 58 to 66 fps while it animates | 59 fps on its animated lock screen |
| Bit rate | 2.9 to 8.2 Mbit/s | 1.2 to 7.1 Mbit/s |
| Dropped packets | 0 in every run | 0 in every run |
| Tunnel | reverse | reverse |
| Stop (sockets closed to server gone) | 0.15 to 0.17 s | 0.15 s |
| Left behind after every run | nothing: `leftovers.clean`, and by hand `ps -A`, `/data/local/tmp`, `adb forward --list`, `adb reverse --list` | nothing (same checks) |
| Sound (`--audio`) | Opus, packets flowing (silence while nothing plays) | Opus, packets flowing |

- **Clean shutdown** also held when the CLI exited abruptly (an error path that skips the
  library's stop): the server exits as soon as its sockets close, and scrcpy's clean-up process
  ends with it. No `scrcpy` or `app_process` server was found on either device after any run.
- **Input.** Proved on the devices' own input dispatchers (`dumpsys input`, recent events):
  injected touches arrive as `source=TOUCHSCREEN` from the injected device (id -1), shown here
  with a gesture that acts on nothing (finger down, a 1 % move, CANCEL); volume down/up arrive as
  key events (and the volume panel appears in the stream); mouse mode creates a real HID mouse on
  the phone (a UHID input device, `source=MOUSE`, `HOVER_MOVE`), and its keyboard; switching back
  removes both. On the tablet the HID pointer showed up in the stream within 9 ms of a move while
  it was awake; HarmonyOS does not draw a mouse pointer on its lock screen. Screen off and on while
  streaming worked on both (frames continued after it came back). Reading the clipboard answered
  on the tablet; on the phone the server sent nothing (scrcpy's server only answers when the
  device returns text: an empty clipboard, or Android 16 refusing the read), and the call timed
  out after 2 s as designed.
- **The tablet's encoder.** Unlike the stock viewer earlier (one capture error at start), no
  session here logged a capture or encoding error (more than ten sessions). Five capture resets in
  a row (`--reset-test 5`; each is what a viewer joining a running stream causes) gave five new
  sessions and key frames, the device logging only "Video capture reset", no drops.
- **Latency.** A clean input-to-picture time needs a screen that is still between inputs; both
  devices kept producing frames (the tablet's lock screen animates at 60 fps; the phone was in use
  or animating), so `--key-latency-probe` and `--mouse-latency-probe` found no still moment. What
  was seen: on the phone's lock screen at 17 fps, the frame after a volume key arrived 13 to 80 ms
  after the key was sent, an upper bound that includes the device's rendering, capture, encoding
  and Wi-Fi. The desktop README gives the part on the PC (about 2 ms).
- **Mouse mode lag on the tablet** (the user's earlier impression with the stock viewer) could not
  be measured without unlocking the tablet. What changes with this engine: switching modes is
  instant (no restart), motion is sent once per animation frame from the web view, and the HID
  path is the same as the viewer's.
- **A device listed twice.** After wireless debugging was switched off and on, adb listed the phone
  as `adb-<name>._adb-tls-connect._tcp` and `adb-<name> (2)._adb-tls-connect._tcp`. Two defects
  showed up and are fixed: the device list parser cut serials at the space (the second entry
  became an unknown USB device), and duplicates of one wireless service were not merged when one
  of them did not answer. Now the serial keeps its space, both entries of one service are merged
  (the newest advertisement is preferred when both answer, and an entry that does not answer is
  folded into the one that does, as an alternate serial). Tests: `devices_edge_cases`,
  `a_wireless_service_listed_twice_keeps_the_newest_when_both_answer`,
  `a_dead_duplicate_of_a_wireless_service_is_folded_into_the_live_one`.
- **A device whose screen goes off** sends no frames, so a viewer saw a frozen picture (and a
  thumbnail of a sleeping device nothing at all). Sessions now ask the device after 2 s without a
  frame (`dumpsys power`, at most every 3 s while quiet) and report `EmbedStatus::device_awake`
  and `EmbedEvent::DeviceScreen { awake }`; frames arriving set it back to awake. Seen on the
  phone: reported asleep a few seconds after it dozed. Test:
  `a_device_whose_screen_goes_off_is_reported_and_frames_mark_it_awake`.
- **Not tested on the devices:** wireless debugging dropping in the middle of a session (it did
  not happen, and it was not to be switched off on purpose; the fake-server test covers a device
  disappearing), virtual displays, codecs other than H.264.

Commands used (all in `axihub-dt embed`): `--volume-test`, `--touch-cancel-test`, `--mouse-test`,
`--screen-off-test`, `--clipboard-get-test`, `--reset-test N`, `--key-latency-probe N`,
`--mouse-latency-probe N`, `--audio`, `--power-off-on-close` (puts a device that was asleep back to
sleep at the end), `--no-power-on`, `--preview`.

## Known limits

- Embedded sessions: sound is delivered as Opus packets (`take_audio`); the desktop shell and the
  web player decode and play it. Only one capture of a device's sound works at a time. Only H.264
  video is exercised end to end.
  The fake device cannot rescale, so the preview profile's frame size against it comes from the
  file it streams.

- Window position/size is only read back on Windows. Elsewhere a switch reuses the start options'
  geometry (or lets scrcpy choose).
- Device watching polls `adb devices -l` (default 1 s, with per-device details fetched once while the
  device stays online). It does not use `adb track-devices`. A watcher with `restart_server: false`
  polls the server's socket instead of spawning adb.
- `Auto` switching chooses Sequential for sessions that turn the screen off, keep the device awake or
  use a virtual display. That rule comes from reasoning about scrcpy's clean-up, not from observation.
- The first closure of a mirror window uses a polite close (`WM_CLOSE` / SIGTERM) and kills scrcpy if
  it has not exited within `stop_grace` (2.5 s default).
- On this PC a refused loopback connection takes about 2 s, so "no adb server running" is detected
  by a 500 ms connect timeout.
- scrcpy's PGP signature is not checked; the pinned SHA-256 is the only integrity check.
