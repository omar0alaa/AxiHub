# AxiHub desktop

The desktop app for AxiHub: a Tauri 2 shell (Rust) with a React + TypeScript UI built by Vite. It targets Windows 11 now and Linux with KDE Plasma (Wayland and X11) next.

**Status (phase 3, Android screens):** the app runs on the shared Rust core (`../core`, 0.3.0) and shows, pairs with and syncs with real devices: phase 1 ([app contract](../docs/08-app-contract.md)) and phase 2 (clipboard, notifications with history, files and links, ring; [phase 2 contract](../docs/09-phase2-contract.md)). Phase 3 adds a **Screen** view for Android devices: their screen in scrcpy's own window, with a touch/mouse input switch, through the device-tools library (`../devicetools`), and the Android **clipboard worker** (automatic clipboard from the device). See [Phase 3: Android screens](#phase-3-android-screens).

- The UI for phase 2 runs on the real core and, unchanged, on the **mock backend** (`pnpm dev:mock`). Which phase 2 areas a device shows comes from the capabilities the core reports, so a paired phone or tablet that still runs the phase 1 app (it announces only `status`) shows them as not available, without errors.
- The Windows platform pieces (clipboard listener and writer, system notifications with reply, file pickers and "show in folder", the ring sound, opening links) are driven by the core's events (`src-tauri/src/hub/mod.rs`, `src-tauri/src/phase2/`). They can also be driven on their own from a hidden **Platform checks** page. Linux has the same interfaces with stub implementations.
- Checked end to end on Windows 11 against `axihub-cli` as a second device (see [Phase 2: what runs where](#phase-2-what-runs-where)).

![Device page, light](docs/screenshots/device-light.png)

## Running it

Requirements: Node 24, pnpm 12, Rust (MSVC toolchain on Windows), and on Windows the Visual Studio 2022 C++ build tools and WebView2 (part of Windows 11). On Linux, Tauri's usual WebKitGTK packages.

### Real mode (the default)

```sh
pnpm install

pnpm tauri dev            # the app in its own window, on the real core
pnpm tauri build --debug  # the app and its installers (MSI and NSIS on Windows)
```

The first Rust build compiles the core and iroh and takes a few minutes. The app starts the core when it starts, keeps running in the tray when the window is closed, and closes the core cleanly when you choose Quit, so other devices see a proper disconnect.

- **Android screens:** the screen tools (the pinned scrcpy 5.0.1 release with its adb, about 11 MB) are downloaded on first use, from a device's Screen tab or Settings, into `%LOCALAPPDATA%\dev.axihub.desktop\devicetools` (`<AXIHUB_DATA_DIR>\devicetools` for a test copy). The Screen feature's own settings and memory are in `%APPDATA%\dev.axihub.desktop\screen.json` (`<AXIHUB_DATA_DIR>\shell\screen.json`). The core's data folder is not touched.
- **Where it keeps its data:** `%APPDATA%\AxiHub` on Windows, `~/.local/share/axihub` on Linux: `secret_key.dpapi` (the device key, encrypted for the current Windows user; on Linux the core's plain-file fallback `secret_key.hex` until a Secret Service store exists), `settings.json`, `paired.json`, `features.json` (clipboard, notification and file settings, including `silent_devices` and `open_links`), `history.db` (notification history, SQLite, titles and texts encrypted with a key derived from the device key), `icons/` (notification icons), `clipboard/` (the last clipboard images of this run) and `logs/` (Export logs writes there). Window size and position are kept by Tauri's window-state plugin under `%APPDATA%\dev.axihub.desktop`. The shell's own cache (the app icon for system notifications, and clipboard images on their way to the core, deleted again at once) is under `%LOCALAPPDATA%\dev.axihub.desktop`. Received files go to `Downloads\AxiHub` unless changed in Settings.
- **A test identity:** set `AXIHUB_DATA_DIR` to a folder to run a copy with its own key, settings and paired list (the real data is then untouched). The app is single-instance, so stop the normal copy first.
- **Device type and name:** the device is a `laptop` when the computer has a battery and a `desktop` otherwise. Its name on first run is the computer name; rename it in Settings.
- **Windows Firewall** asks once for each new executable path when the app first listens (every new build folder asks again during development). Allow it on private networks, or other devices on the network cannot find this one.
- **Start at login** (Settings) writes the login item through tauri-plugin-autostart (a `--minimized` start stays in the tray). It is off by default. The core only stores the setting; the app applies it, and on every start the real login item wins over the stored value (so removing it in Task Manager is respected).
- **Notifications identity:** the first time the shell shows a system notification it registers the app's AppUserModelID for the current user (`HKCU\Software\Classes\AppUserModelId\dev.axihub.desktop`, display name and icon). This is the documented registration for unpackaged apps; the installer's Start menu shortcut carries the same ID. It changes no system setting.
- **Two copies on one computer:** the app is single-instance. To test a second device on the same PC, run `axihub-cli` (from the repository's root workspace) with its own `--data-dir`; `shell` mode drives every phase 2 feature (`--notif-source` makes it a device that originates notifications). Pair them by confirmation code (`pair <id prefix>` in the CLI, with pairing open in the app).
- **Inspecting a running copy:** WebView2 accepts a Chrome DevTools connection when the app is started with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`; that is how the end-to-end checks drove the UI.

### Mock mode (UI development)

```sh
pnpm dev:mock             # UI only, in a browser at http://localhost:1420, mock backend, nothing started
pnpm build:mock           # type-check and build the UI with the mock into dist/
pnpm dev                  # UI only, in a browser: the real backend is wanted, none is reachable, so the mock runs
```

Inside the app, set the flag in the environment: `$env:VITE_HUB_BACKEND = "mock"; pnpm tauri dev` (PowerShell) or `VITE_HUB_BACKEND=mock pnpm tauri dev`. The window then shows the mock UI, but the shell still starts the real core in the background (it does not know the UI chose the mock), so use `pnpm dev:mock` in a browser when nothing at all should touch the network. Pickers, drops and links use the real shell inside the app and browser fallbacks outside it.

The mock (`src/api/mock/`) simulates:

- this device (named after the platform it runs on), with its own status (no battery, Ethernet), offering phase 2 with notifications as a sink only;
- a phone that is online on a direct path, with a battery that drains and charges; a tablet that has been offline for about two hours; a Linux laptop that is connecting at start, comes online through a relay after 5 s and switches to a direct path after 22 s; two unpaired devices on the network ("Den desktop" pairs normally, "Old Inspiron" cannot be reached);
- **notifications** (`phase2.ts`, `notificationFixtures.ts`): about ten days of the phone's history and six of the tablet's (WhatsApp and Messages with Reply and Mark as read, missed and incoming calls, Gmail, Calendar with Snooze, DHL deliveries), four active on the phone and one on the tablet; a new one from the phone every 22 to 38 s, an incoming call that turns into a missed call after 18 s, and the phone's owner reading some on the phone. "Bank" is set to **No history** on the phone (its one-time codes show while active and are forgotten once dismissed); "Instagram" is set to **Off** (nothing ever arrives). Replies and actions reach the phone after 450 ms and clear the notification; they fail with `unreachable` while the device is offline, while a dismissal is remembered and delivered when it reconnects. Bringing the tablet online delivers what it posted while apart as **backfill**;
- **icons:** WhatsApp, Gmail, Calendar and DHL notifications carry a generated icon (the others show the monogram); `stored` and `present` follow the contract (an app set to No history is not stored once dismissed, `silent_devices`, `show_from_others` and backfill decide `present`);
- **clipboard:** content arrives from the phone 8 s after start and every 75 s; "Send my clipboard now" records this computer's content; images over the size limit and devices switched off are skipped;
- **files and links:** at start, one received photo, one failed and one cancelled transfer; 14 s after start a photo arrives from the phone, and 40 s after start a link. Sending takes 0.7 s to be accepted, then progresses four times a second (22 MB/s direct, 2.4 MB/s relayed); a file whose name contains "fail" fails at 45 %; a name without an extension is sent as a folder of photos; transfers fail when their device drops. Received names that exist get a numbered suffix;
- **ring:** ringing an online device (`ring_state_changed` follows: started, stopped here, silenced there after 25 s, lost when the device drops); another device ringing this computer (no sound in the mock).
- **Android screens** (`MockScreen.ts`, phase 3): the tools not downloaded (the default, as on a first run), downloading with progress (11 MB in about 3 s), a failed download; adb running on the shared port, or another adb version in the way; the phone over wireless debugging (switched off, connected, its pairing lost, the pairing dialog open: discovery finds it and the code `123456` pairs); the tablet on a cable (it has no wireless debugging: unplugged, waiting for "Allow USB debugging?", connected, plugged in but not recognised, so it asks which device it is); mirror sessions (opening in 0.9 s, switching input mode, reopening for a changed option, the window closed by the user, the device dropping); the clipboard worker (not running on the phone, so the offer appears when it connects; running after Start; unavailable on the tablet, whose app is too old in the mock); and the wireless-debugging grant (refused as on ColorOS until "Disable permission monitoring" is simulated, then granted).

The lilac **Mock data** strip at the top of every screen has a **Simulate** menu to drive the rest (its Android groups switch the tools, an adb conflict, a failing download, the phone's and the tablet's connection, a closed mirror window, a restart, and the ColorOS developer option): pairing requests and outcomes, each kind of notification (including one from an Off app, which arrives nowhere), a dismissal on the phone, clipboard text or an image, incoming files (with and without needing your OK), the next files sent being declined, a link, the phone ringing this computer and stopping, the phone being silenced after you rang it, taking devices offline and online, and hiding nearby devices. The window title also reads "AxiHub (mock data)". None of these marks appears in real mode.

Mock choices where the contract is silent (to confirm against the core):

- Mock tokens have the real shape, `axihub0:<id hex>:<secret>:<expiry>:<name>`. The UI strips whitespace from pasted tokens; the mock (like the core) also removes all whitespace. A token offer is single use. A paired device appears in `list_nearby` with `paired: true` only while it is online on a direct path.
- `seq` grows with every change of a notification (posting, dismissal), so history pages are newest-first by last change. The UI shows each day's notifications by the time they were posted.
- `clear_notification_history` deletes stored dismissed items and keeps active ones.
- Answering a notification (any action) makes the source app clear it.
- `clear_finished_transfers` sends no event (neither does the core): the store reads `list_transfers` again.
- An offline dismissal shows as dismissed here at once.
- `send_clipboard(null)` sends to every connected device; `send_link` with empty text is `invalid_argument`.

### Platform checks (debug builds)

`Ctrl+Shift+D` opens a hidden page in a debug build of the app (`pnpm tauri dev`, `pnpm tauri build --debug`), or `?view=dev` on the dev server. Each check drives one phase 2 platform piece through the same Rust function the core's events will use, with test data in place of a device; what the pieces report is listed at the bottom (and printed to stderr as `axihub: <piece>: …`).

- **Clipboard:** listen (copy in another program and watch the reports), read now, apply text or a generated 96×64 image as if received.
- **Notifications:** show a test notification (with or without a reply box), reply, press Mark as read or Dismiss in the system notification and see what came back, or withdraw it as if dismissed on its device.
- **Files:** the native picker, "show in folder" for the first picked file, the last files dropped on the window, the default receive folder.
- **Ring:** play and stop the ring sound. **Link:** open a link (non-web links are refused).
- **Screen (Android):** the tools and the adb server, every adb device with its identity status, and per device Mirror, Switch input mode, Stop, Worker status and Start worker. These address a device by its adb serial (`adb:<serial>`, accepted by the shell in debug builds only), so a test copy that is not paired with the device can still drive it.

Release builds refuse every one of these commands; the page says so in a browser or a release build.

The shared checks: `pnpm check` (type-check, lint, unit tests) and `pnpm build`; for the shell, `cargo clippy --all-targets` and `cargo test` in `src-tauri`.

### Review URLs (development only)

On the Vite dev server, query parameters open a given state without clicking. They do nothing in production builds. See `src/app/review.ts`.

| Parameter | Effect |
|---|---|
| `?view=add`, `settings`, `logs`, `self`, `dev`, `device:2` | Open that page first |
| `?tab=overview`, `screen`, `notifications`, `files`, `details` | With `view=device:<n>`, open that view of the device |
| `?screen=first-use`, `fetching`, `failed-download`, `ready`, `session`, `phone-off`, `phone-pairing`, `tablet-prompt`, `tablet-unknown`, `conflict`, `closed` | The mock's Android screen state at start (`device:1` is the phone, `device:2` the tablet) |
| `?theme=light` or `dark` | Force a theme |
| `?simulate=pair`, `pair-wait`, `incoming` | Put the mock into a pairing state |
| `?simulate=ring`, `offer`, `link`, `transfer`, `offline` | This computer rung; files waiting for an answer; a link arriving; a large file being sent; the phone going offline |
| `?mock=empty`, `slow`, `fail`, `phase1` | No devices; a start-up that never finishes; a start-up error; a hub without phase 2 (what a phase 1 peer looks like) |

## The backend switch

The UI talks to one interface, `HubApi` (`src/api/contract.ts`), which mirrors both contracts: every type, command and event, with the contract's own names. Two implementations sit behind it:

| | What it is | When it is used |
|---|---|---|
| `TauriHub` | Calls Tauri commands and listens to Tauri events named exactly as in the contract | **Default.** Inside the app, once the shell's `backend_available` command returns true (it always does in this build) |
| `MockHub` | In-memory simulation | When built with `VITE_HUB_BACKEND=mock`; also in a plain browser, where no core can be reached, and then the mock strip says why |

The flag is read at build time from `.env` (`VITE_HUB_BACKEND=tauri`); `.env.mock` is what `pnpm dev:mock` and `pnpm build:mock` load. A `VITE_HUB_BACKEND` in the environment wins over both files.

Command arguments are sent with the contract's snake_case names (`device_id`, `session_id`, ...). The Rust commands are declared with `#[tauri::command(rename_all = "snake_case")]` to match; Tauri's default would expect camelCase. A failed command rejects with the core's `{ kind, message }`, which `TauriHub` turns into a `HubError` (the `kind` is kept). Events are emitted under the contract's names with the payload alone.

**Feature availability comes from the backend, not from which backend is selected** (`src/lib/features.ts`). A phase 2 feature can be used with a device when this device's own capabilities (`get_self`) include it, the other device offers it (from its last hello, kept while offline), and it is not switched off for that device; notifications additionally need this device to be a `sink` and the other a `source`. The store (`src/state/store.ts`) loads phase 2 state only for what this device's hub implements, never blocks start-up on it, and keeps phase 1 working when a phase 2 load fails. A hub without phase 2 is never asked for phase 2 state.

A second interface, `ShellApi` (`src/api/shell.ts`), is what the shell offers apart from the core: pickers, files dropped on the window, "show in folder", opening links, stopping a ring on this computer, and the platform checks. `TauriShell` inside the app, `BrowserShell` in a browser.

A third, `ScreenApi` (`src/api/screen.ts`), is the Android screen feature, which the shell owns (adb and scrcpy are not the core's): `TauriScreen` (the `screen_*` commands and the `screen_changed` / `screen_notice` events) when the hub is the real one, `MockScreen` when the hub is the mock. `ScreenStore` (`src/state/screenStore.ts`) holds its snapshot; `useScreen` reads it.

## Project structure

```
desktop/
├── src/                        React UI
│   ├── api/
│   │   ├── contract.ts         Both contracts as TypeScript: types, HubApi, events
│   │   ├── shell.ts            ShellApi: pickers, drops, links, platform checks (Tauri or browser)
│   │   ├── screen.ts           ScreenApi: Android screens and the clipboard worker (types and TauriScreen)
│   │   ├── select.ts           Picks mock or Tauri at start-up
│   │   ├── mock/               MockHub, its phase 2 simulation (phase2.ts, notificationFixtures.ts), MockScreen, and tests
│   │   └── tauri/TauriHub.ts   invoke() and listen() with the contract's names
│   ├── state/                  HubStore (event-fed state, phase 2 included), ScreenStore, and React bindings
│   ├── lib/                    View logic: formatting, devices, features (availability), notifications, transfers, screen, prefs
│   ├── app/                    App, Shell (rail + page, drops, incoming events), routes, dev review hooks
│   ├── views/
│   │   ├── device/             The device page: head, view tabs, Overview, Screen, Notifications, Files, Details, rows, dialogs
│   │   ├── IncomingEvents.tsx  Prompts and toasts for what arrives while the user is elsewhere
│   │   ├── DevPanel.tsx        Platform checks (debug builds)
│   │   └── ...                 Rail, SelfPage, Settings, Log, MockStrip, pairing/
│   ├── ui/                     Buttons, switch, lamp, dialog, menu, toasts, sections, page tabs
│   └── styles/                 tokens.css, base.css, app.css
├── src-tauri/                  Rust shell (standalone Cargo project)
│   ├── src/lib.rs              Builder: plugins, commands, close-to-tray, drops, exit handling
│   ├── src/hub/mod.rs          The core: start, every phase 1 command, event forwarding, clean shutdown
│   ├── src/phase2/             Phase 2: contract commands, the seam, the platform half of the core's events
│   ├── src/platform/           Platform pieces: clipboard/, notify/, ring/, files.rs, link.rs (Windows; Linux stubs)
│   ├── src/screen/             Phase 3: tools, adb, device watcher and matching, mirror sessions, clipboard worker
│   ├── src/dev.rs              Platform checks commands (debug builds)
│   ├── src/window.rs, tray.rs, autostart.rs
│   ├── sounds/ring.wav         The ring sound (generated, see below)
│   ├── capabilities/           What the UI may call
│   ├── icons/                  Generated from ../app-icon.svg (`pnpm tauri icon app-icon.svg -o src-tauri/icons`)
│   └── tauri.conf.json
├── docs/screenshots/           The UI in mock mode (headless-browser renders, synthetic data only)
├── .env, .env.mock             The backend flag (see The backend switch)
├── PRODUCT.md, DESIGN.md       Product context and the design system
└── app-icon.svg                Source of the app icon
```

### What the shell does

- **The core:** started on Tauri's async runtime at launch (`hub::start`), kept in managed state. A start that fails (for example a locked key store) is returned by `get_self`, the UI's first call, so the start-up screen shows the message; "Try again" calls it again, which tries to start the core again.
- **Commands and events:** one Tauri command per contract command, each mapped to the core method of the same name; every core event is forwarded under its contract name (the phase 2 ones run their platform half first), and a lagging receiver is refreshed with full values (self, paired, nearby, transfers, and a history reload per device).
- **Tray:** an icon with "Open AxiHub", one line per paired device ("Phone  ·  Online · 64%", rebuilt when a line changes, from `paired_changed`), and "Quit AxiHub". A left click toggles the window on Windows; on KDE the icon shows its menu.
- **Close to tray:** closing the window hides it; the process keeps running. Only Quit ends it. Quit first closes every connection gracefully (up to 6 seconds), and at the same time every Android mirror session and the adb server if AxiHub started it, then exits.
- **Android screens:** `src-tauri/src/screen/` (see [Phase 3: Android screens](#phase-3-android-screens)): the `screen_*` commands, the `screen_changed` snapshot and `screen_notice` events. It uses `PairedDevice.addresses` (core 0.4.0) as the addresses for recognising a device, and follows `paired_changed`.
- **Single instance:** starting the app again focuses the running window.
- **Window state:** size, position and maximised state are remembered between runs (tauri-plugin-window-state). Visibility is not restored; the app decides it.
- **Start at login:** tauri-plugin-autostart, launching with `--minimized` so a login start stays in the tray. Off by default; `update_settings` applies a change through `autostart::apply` (and undoes it if the core refuses the change), and start-up reconciles the stored setting with the real login item.
- **`backend_available`:** returns `hub::CORE_WIRED`, which is true.
- **Start options:** `notification_source: false` (this computer is a notification sink only) and `default_receive_dir` = `Downloads\AxiHub`.

Not done in the shell: a Secret Service or KWallet `SecretStore` for Linux (the core falls back to a plain key file there), and a graceful close when Windows ends the session (log-off or shutdown); the other devices then notice by timeout.

### Phase 2 platform pieces (`src-tauri/src/platform/`)

Each works on its own, knows nothing about the core, and has a Windows implementation with a Linux module beside it.

| Piece | Windows (built, checked) | Linux (stub; the plan is in the module) |
|---|---|---|
| **Clipboard** (`clipboard/`) | `AddClipboardFormatListener` on a message-only window on its own thread. Updates are coalesced for 150 ms, then read once, so one copy gives one report and the clipboard is not held while the source still writes. Content marked private (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory` or `CanUploadToCloudClipboard` set to 0) is reported as private and **not read**. Text, and images from the registered `PNG` format or `CF_DIBV5`/`CF_DIB` (converted to PNG). Writing puts `PNG` and `CF_DIB` (or text) plus an `AxiHub.AppliedContent` marker; the listener skips anything with the marker and the sequence number of its own write, so received content is never sent back | X11: XFixes selection events; Wayland on KDE and wlroots: `ext-data-control-v1`; GNOME: manual send only. Private content: `x-kde-passwordManagerHint` = `secret` (already recognised by the shared classifier) |
| **Notifications** (`notify/`) | WinRT toasts (`Windows.UI.Notifications`): title, text, "App · Device" attribution, an inline reply box with Send for the first input action, up to three other actions, and Dismiss. `Activated` gives the button and the typed reply; `Dismissed` with `UserCanceled` is a dismissal; `ToastNotificationHistory::RemoveGroupedTagWithId` withdraws one dismissed elsewhere. Tag: 16 hex characters from source and key | `org.freedesktop.Notifications`: actions, `CloseNotification`, KDE's inline reply |
| **Files** (`files.rs`) | Native pickers (tauri-plugin-dialog), "show in folder" and opening a folder (tauri-plugin-opener), default receive folder `Downloads\AxiHub`. Drops are Tauri's window `DragDrop` event, which carries real paths | Same code (the plugins are cross-platform); unverified |
| **Ring** (`ring/`) | `PlaySoundW` from memory, asynchronous and looping, until stopped. Plays at the app's own volume; the system volume is not raised | Loop the WAV through `pw-play`/`paplay`, or `rodio` |
| **Link** (`link.rs`) | Only `http(s)` links (or bare `www.` addresses) are opened, through the default browser; `file:`, `ms-settings:` and other schemes are refused, as are links with credentials | Same code |

**Why not tauri-plugin-notification:** on desktop it shows a title, a body and an icon only. Action buttons and inline reply are implemented for mobile only, there is no activation callback carrying the pressed button or typed text, and a shown notification cannot be withdrawn by tag. All three are needed, so the shell uses the WinRT toast API directly through the `windows` crate (the version Tauri already uses).

**The ring sound** (`src-tauri/sounds/ring.wav`, 1.9 s, 22.05 kHz mono) is original to AxiHub: it is synthesised by `src-tauri/src/platform/ring/synth.rs` (two bars of four rising notes, C6 E6 G6 C7, with a soft second harmonic, then a pause). No samples or third-party material are involved. It is under the project's own terms and may also be used under **CC0 1.0**. `cargo test` checks that the file matches the generator; `cargo test -- --ignored write_bundled_sound` rewrites it.

### Phase 2: what runs where

The core is reached from the platform pieces only through `src-tauri/src/phase2/`:

- `seam.rs`: **`CoreSeam`**, every call an OS callback thread makes into the core (`clipboard_local_changed`, `notification_action`, `notification_dismiss`, `self_id`, `device_name`). `HubSeam` looks the running hub up per call and spawns the async ones.
- `commands.rs`: the contract commands, one per core method, plus shell commands: pickers, "show in folder", opening a link, the default receive folder, `notification_icon_url`, `stop_local_ring`.
- `mod.rs`: the platform half of each core event, called from `hub::forward` next to emitting the event under its contract name:
  - **`clipboard_received`**: writes `text` or the image at `data_path` to the clipboard when `apply` is set, marked so the listener does not send it back. The local listener (started when the core is up, `on_core_started`, gated by `CORE_PHASE2`) hands every change to `clipboard_local_changed`; content its source marked private is not read and is reported with `sensitive: true` and no content (the core then forgets what it held, so a later send cannot send stale content). `send_clipboard` reads the clipboard first and refuses private content, content that just arrived from another device, and formats AxiHub does not sync.
  - **`notification_changed`**: a system notification when `present`, with reply for `input` actions; withdrawn when `item.state` becomes `dismissed` (here, on the device, or by a mode change). A reply, button or dismissal on it goes back through the seam. Icons: the PNG at `<data_dir>\icons\<hash>.png` for the system notification, and `notification_icon_url` (a `data:` URL, because the web view's CSP allows `data:` images but not files) for the UI.
  - **`link_received`**: with `FileSettings.open_links` (stored by the core, so it holds with the window hidden) a web link is opened in the default browser at once; otherwise, or for text that is not a web link, a system notification with an Open button while the window is not in front. Only `http(s)` and `www.` links are ever opened.
  - **`ring_requested` / `ring_stopped`**: play the sound and bring the window up / stop it. Stopping it here (`stop_local_ring`) also calls `ring_ended`, which tells the device that asked.
  - `transfer_changed`, `transfers_cleared` (the ids the core removed from its list; the UI drops them), `notification_history_changed`, `ring_state_changed` and `link_received` are also emitted to the UI, which owns transfers, history, "is it ringing" and the link list.
- `CORE_PHASE2` (true) starts the clipboard listener and stops `hub::visible_self` from hiding the phase 2 capabilities. Set it to false to see the app as it was before phase 2 was wired.

The UI reads `get_self().capabilities` for what this computer offers and each device's `capabilities` for what it offers, so a phase 1 peer shows the phase 2 areas as not available.

**Checked end to end (2026-11-14, Windows 11, `axihub-cli` as the other device, local network only):** clipboard text and an image each way without echo, private content not sent, manual send; a notification from the CLI as a system notification with its icon, a reply typed in the app reaching the CLI, "Mark as read" and the close and Dismiss buttons of the toast reaching the CLI, dismissal each way (the toast is withdrawn); 92 history items paged 40 at a time without gaps, search, the app filter; the CLI killed and restarted with items posted at start-up arriving as backfill (not presented) and a dismissal made while it was away delivered; `no_history` and `off` apps; a silent device storing without pop-ups; files each way with progress, cancelled from each side, a numbered name instead of overwriting, a folder, "show in folder", clearing finished transfers; links each way, including "open at once"; ring each way, stopped from each side; restart with history and settings intact. Not checked: typing a reply into the toast's own reply box, how the ring sounds, a link arriving while the window is hidden, Linux.

## Phase 3: Android screens

The shell embeds `axihub-devicetools` (`../devicetools`, by path, `default-features = false`) in `src-tauri/src/screen/`. The core is not involved: scrcpy talks to the device over adb, outside the AxiHub connection.

### What it does

- **Tools.** At start the shell looks for an installed bundle (every file is checked against what was recorded when it was installed). If there is none, nothing runs until the user downloads it (a device's Screen tab, or Settings > Android devices). The download is the pinned scrcpy v5.0.1 release, checked against the SHA-256 built into the library; progress reaches the UI at most every 150 ms.
- **adb server.** One `Adb` for the app; see [Which adb server](#which-adb-server) for the port. AxiHub never stops a server it did not start, and stops the one it started when it quits or moves to another port. A server of a different protocol version is left alone and shown as a conflict, with three ways out: give AxiHub its own port, close the other tool, or (after a confirmation) replace it.
- **Devices.** A watcher looks at adb every 1.5 s: it makes sure the adb server is running (`ensure_server` says whether this call started it, which is what makes it the app's own), lists devices, fetches details (model, Android version, addresses) when the list changes or every 60 s, reads each new device's AxiHub identity file, takes whether it runs HarmonyOS and whether it has wireless debugging from the library's device details (HarmonyOS or Android before 11: "not supported", never shown as "off"), and matches it to a paired device (see [How devices are matched](#how-devices-are-matched)).
- **Readiness** per paired Android device, with the reason and what to do: no tools; adb starting or in trouble; not connected (with the route to suggest: wireless debugging for an Android 11+ device that is not HarmonyOS or that has used it before, a cable for HarmonyOS or older Android, both when unknown, plus any connected device that is not recognised); not allowed yet (the USB prompt, or a lost wireless pairing); not answering; ready.
- **Wireless debugging:** discovery (adb's own mDNS), pairing with the six-digit code (then connecting to the same device when its connect service shows up), connecting by address.
- **Mirror sessions,** one per device, in scrcpy's own window titled with the device's name. Input mode (touch or mouse), sound and screen-off are remembered per device, and so is the window's position and size (measured every 2 s while open, used again only if enough of it is still on a screen). Switching the input mode restarts scrcpy in place (the library's overlap switch: about a second, no empty gap); a changed sound or screen-off option restarts the session in the same place (the library's `restart_with`; the old window stays until the new one is up unless the screen is turned off). The window shows AxiHub's icon, not scrcpy's: the session starts scrcpy with `SCRCPY_ICON_DIR` pointing at a folder holding AxiHub's icon as `scrcpy.png` and scrcpy's own `disconnected.png` (scrcpy 5.0.1 reads `SCRCPY_ICON_DIR`, a directory, not the older `SCRCPY_ICON_PATH`). A window closed by the user is not news (the view offers "Open again"); a device dropping or scrcpy failing is a toast.
- **Clipboard worker.** Checked when a paired device becomes reachable over adb and every 30 s after. When it is not running and the device offers clipboard sync, the UI is told (a toast with Start) or, with Settings > Android devices > "Start automatic clipboard by itself" on (off by default), it is started at once. Start and Stop are also in the device's Clipboard section.
- **Keeping wireless debugging on:** a connected device's Screen view shows whether the AxiHub app may switch wireless debugging back on and offers the one-time `WRITE_SECURE_SETTINGS` grant; on ColorOS the refusal comes back with the "Disable permission monitoring" instruction.
- **Quit** stops every mirror session (each window gets a polite close, then a kill after 2.5 s) and the adb server if AxiHub started it, alongside the core's own shutdown. scrcpy also runs in a job object, so even a crash of the app cannot leave it running. A crash can leave an adb server that AxiHub started (adb runs detached by design); the next start attaches to it.

### Which adb server

**The default is the shared server on port 5037.** A USB device can be held by only one adb server at a time, and the tablet can only be used over USB: with a private server, any other Android tool the user starts (Android Studio, a terminal `adb`) would take the tablet away from AxiHub, or AxiHub would take it from them. Sharing 5037 means AxiHub and those tools see the same devices. The cost is that AxiHub shares that server's version: a server speaking the same adb protocol (1.0.41, used by every current adb) is used as it is; a different protocol is left running and reported, never replaced without the user's consent.

**Settings > Android devices > Connection** switches to **Separate**, AxiHub's own server on port 5038, which isolates it from other tools. Wireless devices then work in both (the phone connected to both servers in testing), but a device on a cable can be used by only one of them, and the Screen view's cable help says so.

### How devices are matched

An adb device is matched to a paired AxiHub device by, in order:

1. **The identity file** the AxiHub app writes (`/sdcard/Android/data/dev.axihub/files/axihub-device.json`, read over adb): its `device_id` names the paired device. Authoritative: a serial matched this way is taken away from any other device that claimed it.
2. **Memory:** the device's hardware serial (`ro.serialno`) and adb serials, learned from an earlier match (by file or address), or set by the user with "This is <device>" on a connected device AxiHub cannot identify ("Not <device>? Forget it" undoes that). This also recognises a device that is connected but not yet authorised, whose files cannot be read.
3. **An IP address:** the core does not expose a paired device's addresses, so the shell collects the ones the core logs for its connections (`[conn …] ONLINE … path Direct Ip(10.0.0.27:…)`, the newest six per device) and passes them to the library's IP fallback. An address claimed by two devices matches neither.

### Verified, and where

| What | How | Status |
|---|---|---|
| Download, checksum and install of the tools | Real download into a scratch folder (`AXIHUB_DATA_DIR`) from the Platform checks page, and again in the real-mode app from Pixel phone's Screen tab (11 MB, a few seconds) | Verified (Windows) |
| The shared server on 5037, already running (adb 37.0.1, started by an earlier test) | Attached to, shown as started by another program, not stopped on quit | Verified |
| A separate server on 5038 | Started by the app; the phone appeared on it through mDNS, the tablet (held by 5037 over USB) did not; stopped when switching back to Shared, and on quit | Verified |
| Matching by identity file | Real-mode app with its normal data: Pixel phone (wireless) and MatePad tablet (USB) both matched by their files (both now run app 0.3.1) | Verified |
| HarmonyOS detection, readiness | The tablet detected as HarmonyOS (suggested route: cable); both devices ready | Verified |
| Mirror, input-mode switch, stop | Phone (wireless) and tablet (USB) from the Platform checks page: open, touch to mouse once (957 ms and 897 ms, same window geometry), stop; Pixel phone again from its Screen tab (window titled "Pixel phone"), then stopped | Verified |
| The tablet's capture warning | Shown as a warning on the session, which carried on | Verified |
| Mode and window placement remembered | `screen.json` held each device's last mode and window; the next session opened in that mode | Verified |
| Quit with a session open | `AXIHUB_TEST_QUIT_AFTER_SECS` quit through the normal path: scrcpy, its adb client and the app's own server (5038) were gone; 5037 was left running | Verified |
| Clipboard worker status | Phone: running (left running earlier); tablet: not running. Nothing was started or stopped | Verified (status only) |
| Worker start and stop, the offer toast, starting by itself | Mock only (and the library's fake-adb tests) | Mock only |
| Wireless discovery, pairing with a code, connecting by address | Mock only in the app (the library verified discovery and connect on the phone, pairing against its fake only) | Mock only |
| Wireless-debugging state and grant | State read on the real phone (enabled, not granted). The grant was not run on a real device | State verified, grant mock only |
| Unauthorised, offline and unrecognised devices; an adb version conflict; a failed download | Mock only (and the library's fake-adb tests) | Mock only |
| Sound and screen-off options, restarting a session to apply them | Mock only | Mock only |
| Linux | Not built or run | Unverified |

## Design

The full system is in [DESIGN.md](DESIGN.md). In short: the window is a front-desk key rack. The lacquered rail holds one slot per device, each with a lamp that is lit while the device is in, and the open slot joins the page. Pages are structured by type, dividers and space rather than cards. A device page holds up to five views (Overview, Screen for Android devices, Notifications, Files, Details) as text tabs under its head.

Tokens live in `src/styles/tokens.css` as CSS custom properties, with light values on `:root` and dark values under `prefers-color-scheme: dark` (and `[data-theme="dark"]` to force it).

| Group | Tokens | Notes |
|---|---|---|
| Surfaces | `--ground`, `--ground-sunk`, `--surface`, `--line`, `--line-strong` | Cool, faintly teal neutrals |
| Ink | `--ink`, `--ink-muted`, `--ink-faint`, `--ink-on-accent` | Body text at least 4.5:1 on ground |
| Rail | `--rail`, `--rail-hover`, `--rail-line`, `--rail-ink`, `--rail-ink-muted` | The lacquer shell |
| Accent | `--accent`, `--accent-hover`, `--accent-soft`, `--accent-ink` | Primary actions, switches on, links, the open view tab, progress |
| Lamp | `--live`, `--live-halo`, `--live-on-rail`, `--lamp-off` | Online and connecting only |
| Attention | `--brass`, `--brass-on-rail` | Keyboard focus, unseen changes |
| Status | `--danger` (+ `-hover`, `-soft`), `--warn` | Errors, destructive actions (the confirming button takes `--ink-on-accent`), low battery |
| Mock | `--mock-bg`, `--mock-ink`, `--mock-line` | Lilac, used only to mark simulated data |
| Type | `--font-ui` (Hanken Grotesk), `--font-mono` (JetBrains Mono), `--text-xs` … `--text-2xl`, `--text-code`, `--text-mono` (0.78rem, every mono string) | Fonts are bundled, no network |
| Space, shape, motion | `--space-1` … `--space-16`, `--radius-*`, `--dur-*`, `--ease-*` | 4px base; 120–260 ms ease-out |
| Shadow | `--shadow-pop`, `--shadow-dialog`, `--shadow-chip` | Pop and dialog float over the window; the chip is the chosen segmented option. All three deepen in dark mode |

Window sizes: full rail from 880 px wide, an icon rail from 600 px, and below that the rail becomes a top bar of icon tabs, each with its lamp (the page header names the open device). The minimum window is 380 × 520.

Keyboard: arrow keys move between device tabs (Home and End jump) and between a device page's views, Ctrl+1…9 opens a device tab (1 is this device), Ctrl+, opens settings, Ctrl+Shift+D opens the platform checks (debug builds), Escape declines an incoming pairing request or files waiting for an answer, stops this computer ringing, or closes a menu.

Screenshots in `docs/screenshots/` are all of the mock-data UI (synthetic devices, names and notifications). Phase 3, the Screen view's states: `screen-tools-light` (first use), `screen-downloading-light`, `screen-download-failed-dark`, `screen-wireless-off-dark`, `screen-cable-light` (HarmonyOS, with the "nothing shows up" help open), `screen-allow-dark` (waiting for "Allow USB debugging?"), `screen-unknown-light` (a connected device AxiHub cannot identify), `screen-ready-light`/`-dark`, `screen-open-light`/`-dark`, `screen-closed-dark`, `screen-conflict-light`, `screen-grant-refused-light` (the ColorOS instruction), `clipboard-auto-light` (automatic clipboard in the Clipboard section), `settings-android-dark`, and at 380 px `narrow-screen-open-light`, `narrow-screen-cable-dark`. Phase 2: `device-light`/`-dark` (Overview), `notifications-light`/`-dark`, `reply-light`, `history-search-light`, `history-offline-light`, `device-offline-dark`, `files-light`/`-dark`, `drop-veil-light`, `drop-on-tab-dark`, `details-light`, `settings-light`/`-dark`, `send-link-dark`, `incoming-files-light`, `incoming-ring-dark`, `link-toast-light`, `not-available-light` (what a phase 1 peer shows), and at narrow widths `narrow-overview-light`, `narrow-notifications-dark`, `narrow-files-light` (380 px) and `compact-files-dark` (760 px). Captures of the real-mode app were removed from the published tree because they showed real device names and data; the UI is due for a redesign and will get new ones.

## Tests

`pnpm test` runs Vitest:

- `src/api/mock/MockHub.test.ts`: the mock's pairing state machine and the device commands.
- `src/api/mock/phase2.test.ts`: the phase 2 mock: capabilities (a computer is a notification sink only; a hub without phase 2), history paging by `before_seq` without gaps, search and app filter, Off apps never stored and No history apps forgotten on dismissal, offline history, the history apps, `stored` and `present`, silent devices, icons, clearing and expiry, replies and their validation, `unreachable` offline with dismissals delivered on reconnect, backfill not presented as new, a call becoming a missed call, clipboard apply and limits, transfers (clearing finished ones, progress at most four times a second, failure, cancel, a device dropping, folders, accept and decline, numbered names), links, and ring state (started, stopped, silenced there, lost).
- `src/state/store.test.ts`: the event-fed store, including phase 2 loading only when this device's hub implements it, start-up surviving a failed phase 2 load, active notifications and unseen marks, transfers (and clearing finished ones), links, ring state from `ring_state_changed` and history reloads.
- `src/api/mock/MockScreen.test.ts`: the Android screen mock: first use and the download with progress (and a failed one), pairing with a code, a session opening, switching input mode and its window being closed, a device dropping mid-session, restarting for a changed option, saying which device an unrecognised one is, waiting for Allow, the worker (started on the phone, too old on the tablet), the ColorOS grant refusal then success, an adb conflict cleared by a separate port.
- `src/lib/screenLogic.test.ts`: the Screen view's logic: which devices have the view and where it sits, the state shown for every readiness (tools, adb in the way, connect by route, not allowed, not answering, ready, open), how a session ended, the download line, HarmonyOS wording, automatic clipboard in every case, the wireless-debugging grant, pairing codes and addresses.
- `src/lib/viewLogic.test.ts` and `src/lib/phase2Logic.test.ts`: formatting, tab order, state summaries, feature availability from capabilities (core, peer, roles, switched off), device views, drop decisions, day labels and grouping, merging pages and live changes, filters, transfer status and speed, links, routes, logs, errors.

`cargo test` in `src-tauri` runs the shell's tests: the Screen feature's logic (the core's addresses as known devices, matching by file, memory, manual choice and address, learning and moving a serial on a file match, routes, readiness in order, facts, window placements that are off-screen) and its settings file; clipboard classification of private and own content, DIB to and from RGBA and PNG (24 and 32 bit, bottom-up and top-down, bit fields, alpha), toast XML (escaping, the reply box, the button limit) and reading back activations, presentation IDs, link filtering, the ring sound's format and that the bundled file matches its generator, the receive folder, and the base64 encoder behind notification icons.
