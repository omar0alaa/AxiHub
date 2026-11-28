# AxiHub desktop

The desktop app for AxiHub: a Tauri 2 shell (Rust) with a React + TypeScript UI built by Vite. It targets Windows 11 now and Linux with KDE Plasma (Wayland and X11) next.

**Status (phase 3, Android screens):** the app runs on the shared Rust core (`../core`, 0.6.0) and shows, pairs with and syncs with real devices: phase 1 ([app contract](../docs/08-app-contract.md)) and phase 2 (clipboard, notifications with history, files and links, ring; [phase 2 contract](../docs/09-phase2-contract.md)). Phase 3 adds Android screens through the device-tools library (`../devicetools`): adb, the screen tools, wireless debugging, the scrcpy viewer window, and the Android **clipboard worker** (automatic clipboard from the device). See [Phase 3: Android screens](#phase-3-android-screens). **Live screens inside the app** (the device's screen decoded and drawn by the web view, with touch and mouse control) are built as an engine, a delivery path and a framework-free player; see [Live screens inside the app](#live-screens-inside-the-app).

**The interface is the Tabletop design** (`../design/tabletop/`): the home screen is a desk with every device drawn as itself, and a device's page has its live screen as the centrepiece, started when the page opens, with a remote beside it and a pop-out window per device. See [The interface (Tabletop)](#the-interface-tabletop).

- The UI for phase 2 runs on the real core and, unchanged, on the **mock backend** (`pnpm dev:mock`). Which phase 2 areas a device shows comes from the capabilities the core reports, so a paired phone or tablet that still runs the phase 1 app (it announces only `status`) shows them as not available, without errors.
- The Windows platform pieces (clipboard listener and writer, system notifications with reply, file pickers and "show in folder", the ring sound, opening links) are driven by the core's events (`src-tauri/src/hub/mod.rs`, `src-tauri/src/phase2/`). They can also be driven on their own from a hidden **Platform checks** page. Linux has the same interfaces with stub implementations.
- Checked end to end on Windows 11 against `axihub-cli` as a second device (see [Phase 2: what runs where](#phase-2-what-runs-where)).
- **Phase 3 on core 0.6.0** ([phase 3 contract](../docs/10-phase3-contract.md), design `spec/phase3.md`): a device page has papers (Overview, Messages, Calls, Files) with a switcher in the top bar; texts with search, SIM choice, send states and a reply toast (a Windows notification with a reply box when the window is not in front); calls with a separate always-on-top call window that never takes focus, history and a dial pad; media controls per device and this PC as a media source (Windows media session, art as `media_art`); a file browser for the phone's folders and "Folders your devices can open"; the screen without debugging (`screen_session_*`, drawn by the same WebCodecs player as the adb route). Shell code: `src-tauri/src/phase3/` and `src-tauri/src/screen/basic.rs`.
- **Call audio** goes through `../phoneline` (Helper backend at `<resources>/phoneline/axihub-phoneline-host.exe`). `AXIHUB_PHONELINE=fake:<scenario>` runs its in-process fake instead, for testing without a phone or a registered package; the package is registered only when the user clicks the setup card's button. Without call audio, answering and dialling still reach the phone through the core.

![The desk, light](docs/screenshots/home-wide-light.png)

![A phone's page with its live screen (mock), dark](docs/screenshots/device-live-wide-dark.png)

## Running it

Requirements: Node 24, pnpm 12, Rust (MSVC toolchain on Windows), and on Windows the Visual Studio 2022 C++ build tools and WebView2 (part of Windows 11). On Linux, Tauri's usual WebKitGTK packages.

### Real mode (the default)

```sh
pnpm install

pnpm tauri dev            # the app in its own window, on the real core
pnpm tauri build --debug  # the app and its installers (MSI and NSIS on Windows)
```

The first Rust build compiles the core and iroh and takes a few minutes. The app starts the core when it starts, keeps running in the tray when the window is closed, and closes the core cleanly when you choose Quit, so other devices see a proper disconnect.

- **Android screens:** the screen tools (the pinned scrcpy 5.0.1 release with its adb, about 11 MB) are downloaded on first use, from a device's page or Settings › Screen view, into `%LOCALAPPDATA%\dev.axihub.desktop\devicetools` (`<AXIHUB_DATA_DIR>\devicetools` for a test copy). The Screen feature's own settings and memory are in `%APPDATA%\dev.axihub.desktop\screen.json` (`<AXIHUB_DATA_DIR>\shell\screen.json`). The core's data folder is not touched.
- **Where it keeps its data:** `%APPDATA%\AxiHub` on Windows, `~/.local/share/axihub` on Linux: `secret_key.dpapi` (the device key, encrypted for the current Windows user; on Linux the core's plain-file fallback `secret_key.hex` until a Secret Service store exists), `settings.json`, `paired.json`, `features.json` (clipboard, notification and file settings, including `silent_devices` and `open_links`), `history.db` (notification history, SQLite, titles and texts encrypted with a key derived from the device key), `icons/` (notification icons), `clipboard/` (the last clipboard images of this run) and `logs/` (Export logs writes there). Window size and position are kept by Tauri's window-state plugin under `%APPDATA%\dev.axihub.desktop`. The shell's own cache (the app icon for system notifications, and clipboard images on their way to the core, deleted again at once) is under `%LOCALAPPDATA%\dev.axihub.desktop`. Received files go to `Downloads\AxiHub` unless changed in Settings.
- **A test identity:** set `AXIHUB_DATA_DIR` to a folder to run a copy with its own key, settings and paired list (the real data is then untouched). A debug build with `AXIHUB_DATA_DIR` set is a **test copy**: it skips the single-instance and window-state plugins, so it runs beside the normal copy and does not move its window, and keeps the shell's own files (`shell.json`, `screen.json`) under `<AXIHUB_DATA_DIR>\shell`.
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

- **Live screens** (`src/live/mockScreen.ts`): with the mock, a device's page plays a synthetic screen drawn on the canvas (a home screen of app tiles, an opened app, the recent apps; the tablet in landscape) that follows touch and mouse input, Back, Home and Recents, and can drop its connection (retried at 4, 8 and 16 s), go dark (the device's own screen off) or fail to start (the review URLs below).
- **The desk** (`MockHubOptions.scenario`): `desk` (the default on the dev server) is this PC, Pixel phone, MatePad tablet and Linux laptop (asleep, on the shelf); `extraDevices` adds up to five more (Work laptop, Living room tablet, Office desktop, Old phone, Spare phone) for crowded desks; `phone` is this PC and the phone; `empty` is the first run.

The **Mock data** chip in the top bar (shown only with the mock) opens a menu that drives the rest: a notification arriving, photos arriving (saved, or asking first), a link, the clipboard, being rung, a computer asking to pair, a failing send, devices sleeping and waking; the live screen dropping or going dark, wireless debugging off, the tablet's cable unplugged or asking "Allow USB debugging?", the screen tools missing or failing to download, another Android tool in the way, both devices popped out side by side; desks of 1, 2, 4, 5 and 9 devices; every problem on one page, a failed start, the platform checks; theme and reduced motion. The window title also reads "AxiHub (mock data)". None of these marks appears in real mode.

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
- **Screen (Android):** the tools and the adb server, every adb device with its identity status, and per device Mirror, Switch input mode, Stop, **Open in a page** (as a phone or a tablet: the Tabletop device page with its live screen, remote and pop-out, for a device the test copy is not paired with), Worker status and Start worker. These address a device by its adb serial (`adb:<serial>`, accepted by the shell in debug builds only), so a test copy that is not paired with the device can still drive it.
- **Fake device:** an adb port and serial for `axihub-fake-device` (see the device-tools README), opened as a phone or a tablet page. The page's live screen, remote and pop-out window then run against the fake, which streams a looping H.264 file and logs every control message: that is how pop-out windows were tested without touching a real device. The port is kept in the web view's storage (`axihub.debug.fakeAdb`) and passed as the stream's `debug_adb_port`, which release builds ignore.

Release builds refuse every one of these commands; the page says so in a browser or a release build.

The shared checks: `pnpm check` (type-check, lint, unit tests) and `pnpm build`; for the shell, `cargo clippy --all-targets` and `cargo test` in `src-tauri`.

### Review URLs (development only)

With the mock backend (dev server or mock build), query parameters open a given state without clicking; they mirror the Tabletop prototype's. They do nothing with the real backend. See `src/app/review.ts`.

| Parameter | Effect |
|---|---|
| `?view=home`, `device`, `history`, `pair`, `settings`, `log`, `transfers`, `thisdevice`, `appmodes`, `firstrun`, `errors`, `dev`; `?mock=fail` | Open that page first (`errors` is every problem state on one page; `mock=fail` the failed start) |
| `&device=phone`, `tablet`, `laptop`, `pc` | Which device `view=device` shows (default the phone) |
| `&live=starting`, `lost`, `failed`, `popped`, `off`, `mouse`, `asleep`, `focus`, `wireless`, `cable`, `allow`, `tools`, `adb` | The live screen's state on the device page: starting, the connection lost (retrying), could not get it back, in its own window, stopped, mouse mode, the device's screen off, the control hint; or the help instead: wireless debugging off, the cable unplugged, "Allow USB debugging?", tools not downloaded, another Android tool in the way |
| `&state=ringing`, `reply`, `notify`, `offline`, `two-popped` | A device ringing; a reply open; a notification just arrived; the history while the device is asleep; two devices popped out |
| `&count=1`, `2`, `5`, `9` | How many devices are on the desk (1 is the first run) |
| `&step=code` (pair), `progress`, `done` (a file being sent, sent) | |
| `&prompt=files`, `saved`, `link`, `ring`, `pairreq`, `failed` | An incoming prompt or toast: files asking first, files saved, a link, this PC rung, a pairing request, a failed send |
| `&sec=<settings section>`, `&theme=light` or `dark`, `&motion=reduced` | |
| `?mock=empty`, `slow`, `phase1` | No devices; a start-up that never finishes; a hub without phase 2 |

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
│   ├── screen-player/          Live screens: the framework-free player (WebSocket, WebCodecs, canvas, input) and its tests
│   ├── screen-lab/             The screen lab page (debug builds; screen-lab.html at the project root)
│   ├── state/                  HubStore (event-fed state, phase 2 included), ScreenStore, and React bindings
│   ├── lib/                    View logic: formatting, devices, features (availability), notifications, transfers, screen
│   ├── tabletop/               The device drawings: model specs in mm (models.ts), the desk layout (layout.ts), the
│   │                           drawing and its faces (Device.tsx, Face.tsx), lift/hop/ring motion, desk data (useDesk.ts)
│   ├── live/                   Live sessions: LiveStore (start, retry, stop, pop-out hand-over), the real and mock
│   │                           sources, the mock's synthetic screen, pop-out hosts (native windows, or in-page)
│   ├── motion/spring.ts        The springs (snappy, smooth, bouncy, gentle, drag), FLIP, reduced motion
│   ├── app/                    App (top bar, page host, keyboard), routes and page transitions (pick-up, put-down),
│   │                           drag and drop onto devices, sending, prefs, the activity log, review hooks
│   ├── popout/main.tsx         A pop-out window's page (popout.html at the project root)
│   ├── views/
│   │   ├── home/               The desk: devices, shelf, footprint, notification slips; shelves on narrow windows
│   │   ├── device/             The device page: the stage (live screen, states, remote, help cards), the sheet
│   │   │                       (actions, notifications, clipboard, files, settings), notification slips
│   │   ├── pair/, history/, settings/, transfers/, activity/, thispc/, appmodes/, firstrun/, problems/, popout/
│   │   ├── Incoming.tsx        Prompts and toasts for what arrives while the user is elsewhere
│   │   ├── MockMenu.tsx        The Mock data menu (mock only)
│   │   └── DevPanel.tsx        Platform checks (debug builds)
│   ├── ui/                     Icons, buttons, switch, segmented control, dialog, menu, toasts
│   ├── assets/fonts/           Bricolage Grotesque (variable, latin and latin-ext) and its OFL licence
│   └── styles/                 tokens.css, fonts.css, desk.css (the drawings), app.css, more.css
├── src-tauri/                  Rust shell (standalone Cargo project)
│   ├── src/lib.rs              Builder: plugins, commands, close-to-tray, drops, exit handling
│   ├── src/popout.rs           Pop-out windows: open, focus, close, list; placement beside the last one
│   ├── src/hub/mod.rs          The core: start, every phase 1 command, event forwarding, clean shutdown
│   ├── src/phase2/             Phase 2: contract commands, the seam, the platform half of the core's events
│   ├── src/platform/           Platform pieces: clipboard/, notify/, ring/, files.rs, link.rs (Windows; Linux stubs)
│   ├── src/screen/             Phase 3: tools, adb, device watcher and matching, mirror sessions, clipboard worker,
│   │                           live.rs (live screens: embedded sessions over a local WebSocket)
│   ├── src/dev.rs              Platform checks commands (debug builds)
│   ├── src/window.rs, tray.rs, autostart.rs
│   ├── sounds/ring.wav         The ring sound (generated, see below)
│   ├── capabilities/           What the UI may call
│   ├── icons/                  Generated from ../app-icon.svg (`pnpm tauri icon app-icon.svg -o src-tauri/icons`)
│   └── tauri.conf.json
├── docs/screenshots/           The UI in mock mode (headless-browser renders, synthetic data only)
├── .env, .env.mock             The backend flag (see The backend switch)
├── PRODUCT.md, DESIGN.md       Product context; DESIGN.md points to the Tabletop spec and notes the implementation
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

- **Tools.** At start the shell looks for an installed bundle (every file is checked against what was recorded when it was installed). If there is none, nothing runs until the user downloads it (a device's page, or Settings › Screen view). The download is the pinned scrcpy v5.0.1 release, checked against the SHA-256 built into the library; progress reaches the UI at most every 150 ms.
- **adb server.** One `Adb` for the app; see [Which adb server](#which-adb-server) for the port. AxiHub never stops a server it did not start, and stops the one it started when it quits or moves to another port. A server of a different protocol version is left alone and shown as a conflict, with three ways out: give AxiHub its own port, close the other tool, or (after a confirmation) replace it.
- **Devices.** A watcher looks at adb every 1.5 s: it makes sure the adb server is running (`ensure_server` says whether this call started it, which is what makes it the app's own), lists devices, fetches details (model, Android version, addresses) when the list changes or every 60 s, reads each new device's AxiHub identity file, takes whether it runs HarmonyOS and whether it has wireless debugging from the library's device details (HarmonyOS or Android before 11: "not supported", never shown as "off"), and matches it to a paired device (see [How devices are matched](#how-devices-are-matched)).
- **Readiness** per paired Android device, with the reason and what to do: no tools; adb starting or in trouble; not connected (with the route to suggest: wireless debugging for an Android 11+ device that is not HarmonyOS or that has used it before, a cable for HarmonyOS or older Android, both when unknown, plus any connected device that is not recognised); not allowed yet (the USB prompt, or a lost wireless pairing); not answering; ready.
- **Wireless debugging:** discovery (adb's own mDNS), pairing with the six-digit code (then connecting to the same device when its connect service shows up), connecting by address.
- **Mirror sessions,** one per device, in scrcpy's own window titled with the device's name. Input mode (touch or mouse), sound and screen-off are remembered per device, and so is the window's position and size (measured every 2 s while open, used again only if enough of it is still on a screen). Switching the input mode restarts scrcpy in place (the library's overlap switch: about a second, no empty gap); a changed sound or screen-off option restarts the session in the same place (the library's `restart_with`; the old window stays until the new one is up unless the screen is turned off). The window shows AxiHub's icon, not scrcpy's: the session starts scrcpy with `SCRCPY_ICON_DIR` pointing at a folder holding AxiHub's icon as `scrcpy.png` and scrcpy's own `disconnected.png` (scrcpy 5.0.1 reads `SCRCPY_ICON_DIR`, a directory, not the older `SCRCPY_ICON_PATH`). A window closed by the user is not news; a device dropping or scrcpy failing is a toast. In the Tabletop interface the device page shows the live screen inside the app, and its pop-out is AxiHub's own window (see [Pop-out windows](#pop-out-windows)); the scrcpy viewer is offered only when the web view cannot decode video.
- **Clipboard worker.** Checked when a paired device becomes reachable over adb and every 30 s after. When it is not running and the device offers clipboard sync, the UI is told (a toast with Start) or, with Settings › Screen view › "Start automatic clipboard by itself" on (off by default), it is started at once. Start and Stop are also in the clipboard card of the device's page.
- **Keeping wireless debugging on:** a connected device's page (its connection facts) shows whether the AxiHub app may switch wireless debugging back on and offers the one-time `WRITE_SECURE_SETTINGS` grant; on ColorOS the refusal comes back with the "Disable permission monitoring" instruction.
- **Quit** stops every mirror session (each window gets a polite close, then a kill after 2.5 s) and the adb server if AxiHub started it, alongside the core's own shutdown. scrcpy also runs in a job object, so even a crash of the app cannot leave it running. A crash can leave an adb server that AxiHub started (adb runs detached by design); the next start attaches to it.

### Which adb server

**The default is the shared server on port 5037.** A USB device can be held by only one adb server at a time, and the tablet can only be used over USB: with a private server, any other Android tool the user starts (Android Studio, a terminal `adb`) would take the tablet away from AxiHub, or AxiHub would take it from them. Sharing 5037 means AxiHub and those tools see the same devices. The cost is that AxiHub shares that server's version: a server speaking the same adb protocol (1.0.41, used by every current adb) is used as it is; a different protocol is left running and reported, never replaced without the user's consent.

**Settings › Screen view › Android connection** switches to **Separate**, AxiHub's own server on port 5038, which isolates it from other tools. Wireless devices then work in both (the phone connected to both servers in testing), but a device on a cable can be used by only one of them, and the device page's cable help says so.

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

## Live screens inside the app

The engine under the Tabletop interface: each Android device's live screen drawn by the web view itself, on the device's page and in its pop-out window, with touch and mouse control. The scrcpy viewer window (above) remains as the fallback for a web view that cannot decode video.

```
device ── adb ── scrcpy-server ──(video, control sockets)── axihub-devicetools::embed (Rust)
                                                                 │  VideoItem stream, Control
                                                     src-tauri/src/screen/live.rs
                                                                 │  ws://127.0.0.1:<port>/live/<stream>?token=…
                                                     src/screen-player (TypeScript, no framework)
                                                                 │  WebCodecs VideoDecoder → <canvas>
                                                     the new interface (any framework)
```

- **Library** (`../devicetools`, `embed`): starts scrcpy's server without its viewer, hands out the encoded video and a typed control channel, both input modes, lifecycle and clean shutdown. See its README, "Embedded sessions".
- **Shell** (`src-tauri/src/screen/live.rs`): one embedded session per device and profile, delivered over a local WebSocket to any number of players; input comes back on the same socket.
- **Player** (`src/screen-player/`): decodes and draws one stream on one canvas, maps pointer, wheel and keyboard to the device in both modes, handles rotation and resizing, reports status and statistics. Independent of the React components; several run at once.
- **Screen lab** (`screen-lab.html`, `src/screen-lab/`, debug builds): one or two live screens with every control and live statistics, the web view's decoding support, and the delivery benchmark.

### Delivery path: what was measured and chosen

Three ways to get binary frames from the Rust shell into the web view were considered; two were measured on this PC (WebView2 157, Windows 11, debug build) with the lab's benchmark: the shell sends N messages stamped with their send time, the page records arrival.

| Messages | WebSocket: latency avg / p95 | IPC channel: latency avg / p95 | WebSocket throughput | IPC channel throughput |
|---|---|---|---|---|
| 1 KB, 600 as fast as possible | 1.4 / 1.8 ms | 4.1 / 7.1 ms | 79 MB/s | 5.7 MB/s |
| 30 KB, 600 as fast as possible | 0.6 / 0.9 ms | 208 / 263 ms (queue builds) | 1132 MB/s | 128 MB/s |
| 200 KB (key-frame sized), 100 as fast as possible | 1.2 / 1.7 ms | 72 / 105 ms | 948 MB/s | 171 MB/s |
| 30 KB every 16 ms (a 60 fps stream) | 0.1 / 0.2 ms | 2.0 / 2.5 ms | | |
| 8 KB every 16 ms (a preview stream) | 0.2 / 0.3 ms | 1.7 / 2.3 ms | | |

- **Tauri IPC channel** (`tauri::ipc::Channel`): every raw message over 1 KB becomes a script evaluation in the page plus a fetch of the body through the IPC custom protocol (Tauri 2.12, `ipc/channel.rs`), which costs about 2 ms per message even when paced and backs up to hundreds of milliseconds in a burst (a key frame after a rotation, or two streams at once).
- **Custom URI scheme**: Tauri 2 answers a request with one complete body; it cannot stream, so frames would need one request each (polling), with the same per-request cost as the channel's fetch. Not built.
- **Local WebSocket** (chosen): binary frames go straight into the web view's network stack, latency stays under 2 ms in every case, and input travels back on the same socket without an IPC call per pointer move. WebView2 and WebKitGTK both implement WebSockets natively. The cost is a local port, guarded as described below.

The CSP allows `ws://127.0.0.1:*` for this (`tauri.conf.json`).

### What each web view engine supports

| | WebView2 (Windows) | WebKitGTK (Linux) |
|---|---|---|
| WebSocket (binary frames) | Yes (measured above) | Yes |
| WebCodecs `VideoDecoder`, H.264 | **Yes, hardware**: `isConfigSupported` answers yes for `prefer-hardware` and for the AVC format with a description; every lab run decoded with `prefer-hardware` | WebCodecs since WebKitGTK 2.44 (March 2024), backed by GStreamer; H.264 needs a GStreamer H.264 decoder installed (gst-libav, or openh264/VA-API/V4L2 elements). Not run here |
| Bitstream | Annex B or AVC | AVC with an avcC description is what WebKit's implementation follows from the spec; the player always converts to AVC, so one path serves both |
| Canvas `drawImage(VideoFrame)` | Yes | Yes where WebCodecs is |
| Pointer Lock (mouse mode) | Yes (`requestPointerLock` present) | Yes |

**Fallback when WebCodecs is missing** (older WebKitGTK, or no GStreamer H.264 decoder): the player says so (`state: "error"`, "This web view cannot decode video (no WebCodecs)") rather than showing nothing. The options, in the order to try: (1) Media Source Extensions with fragmented MP4, muxed in the shell or the page (WebKitGTK's MSE also runs on GStreamer and adds roughly 100 to 300 ms of buffering, acceptable for thumbnails, poor for control); (2) a WebAssembly software H.264 decoder in a worker (CPU cost grows with resolution: fine for 480 px previews, heavy at 1920 px); (3) decoding in the Rust shell (GStreamer or openh264) and sending JPEG or raw frames, previews only. None is built; the probe in `probeDecodeSupport()` tells the UI which case it is in.

### Using it from the interface

```ts
import { ScreenPlayer, startLiveScreen, stopLiveScreen, onLiveScreensChanged, probeDecodeSupport } from "../screen-player";

// 1. Start (or join) the stream of a paired device. Profile "full" (1920 px, 60 fps, 8 Mbit/s, wakes the
//    screen) for the device page, "preview" (480 px, 15 fps, 0.8 Mbit/s, never wakes the device) for tiles.
const { url, stream } = await startLiveScreen(deviceId, "preview", { input_mode: "touch" });

// 2. One player per canvas. The canvas's CSS size decides the drawing size; the player follows it.
const player = new ScreenPlayer({
  canvas,                       // HTMLCanvasElement, sized by CSS
  url,
  interactive: false,           // tiles: no input; the device page: true (default)
  fit: "contain",               // or "cover"
  pixelRatio: 1,                // tiles may draw at 1x; default devicePixelRatio
  onStatus: (s) => {},          // state: connecting | waiting | playing | reconnecting | ended | error; message;
                                // width/height of the video; inputMode; screenOn; deviceName; pointerLocked;
                                // deviceAwake (false: the device's screen is off and no frames come: show "screen off")
  onStats: (s) => {},           // once a second: fps received/decoded/drawn, kbps, decodeMs, shellToPageMs,
                                // pcLatencyMs, arrivalJitterMs, rttMs, dropped, keyFrames, codec, acceleration
  onFrame: (f) => {},           // optional, after each drawn frame (timestamps)
});
player.start();

// Sound: start the stream with { audio: true } and create the player with { audio: true };
// player.enableAudio() resumes the audio context (call it from a click where a gesture is needed).

// 3. Controls (all fire-and-forget except the clipboard).
player.setInputMode("mouse");   // "touch" | "mouse"; instant, nothing restarts
player.action("back");          // back home app_switch power volume_up volume_down menu rotate notifications settings collapse key_frame
player.setScreenPower(false);   // the device's own display off while it keeps streaming
player.text("hello");
await player.setClipboard("text"); const clip = await player.getClipboard();

// 4. Done with this view. The stream stops by itself 20 s after its last viewer leaves, or now:
player.destroy();
await stopLiveScreen(stream.stream_id);

// Every stream's state, after each change (also screen_live_list):
const unlisten = await onLiveScreensChanged((streams) => {});
```

- **Several players.** Each canvas gets its own player; the home screen can run one per reachable device. Two players on the same device and profile share one stream (one device server); different profiles run two device servers side by side.
- **Input, touch mode** (the canvas takes focus on click): the left button or a finger is a touch (several fingers on a touch screen are several pointers, with pressure), drags that leave the picture continue along its edge, the wheel scrolls at the pointer, right click is Back and middle click is Home (as in scrcpy). Printable keys are typed as text so the computer's keyboard layout is respected; Enter, Backspace, arrows, function keys and anything with Ctrl, Alt or Meta are sent as Android key events with their meta state.
- **Input, mouse mode**: the device gets a HID mouse and keyboard. The first click captures the pointer (Pointer Lock; Escape releases it, and `status.pointerLocked` says when it is captured so the UI can show "Esc to release"); motion, five buttons and the wheel go to the device's mouse, every key goes to its keyboard by physical position. Leaving the window, losing the capture or switching modes releases anything held.
- **Rotation**: the video size changes in the stream; the player reconfigures its decoder, keeps the aspect ratio in the canvas, and maps input with the new size. Positions are always sent with the size of the frame on screen, which is what the device server checks.
- **Errors**: a stream that cannot start rejects `startLiveScreen` with `{ kind, message }` (for example `not_connected`, `device_not_ready`, `no_tools`); one that ends later sends `state: "ended"` with the reason (stopped, device disconnected, the device's server stopped, connection lost). A dropped socket is retried three times.

### The shell side

Commands (snake_case arguments; failures reject with `{ kind, message }`):

| Command | What it does |
|---|---|
| `screen_live_start(device_id, profile, options?)` → `{ url, stream }` | Starts the stream for a paired device (`adb:<serial>` too in debug builds) in `full` or `preview`, or returns the running one. `options`: `input_mode`, `turn_screen_off`, `max_size`, `max_fps`, `video_bit_rate`, `power_on`, `power_off_on_close` (turn the screen off again when the stream stops), `audio` (forward the device's sound; one capture of a device's sound at a time, so a pop-out window with sound competes for it) |
| `screen_live_stop(stream_id)` | Stops it; its viewers get `ended` |
| `screen_live_list()` → `LiveView[]` | Every stream: id, device, profile, phase, size, input mode, screen on, `device_awake`, viewers, audio codec, end reason, time to first frame |
| event `screen_live_changed` | The whole list after every change |

- **Security**: the WebSocket listens on 127.0.0.1 only, on a port the OS picks, and accepts a connection only with this run's random 128-bit token in the URL (compared in constant time) and the app's own Origin (`http://tauri.localhost`, `tauri://localhost`, and the Vite dev server in debug builds). The token reaches the page only through `screen_live_start`.
- **Viewers**: each viewer joins with a `hello` message, the stream's current size and configuration, and a freshly requested key frame, so a late viewer shows a picture within a frame or two. A viewer that falls behind (90 queued frames) skips to the next key frame on its own; others are not affected.
- **Lifetime**: a stream nobody has watched for 20 s stops; Quit stops every stream alongside the viewer sessions; an ended stream stays listed for a minute with its reason.
- **Wire format** (documented in `live.rs` and `src/screen-player/wire.ts`): binary frames with a 32-byte header (kind, sequence, PTS, when the shell read the packet, when it queued it) followed by the payload (Annex B video; kinds 5 and 6 carry the audio configuration and audio packets); JSON text frames for status and input. Every viewer is sent the stream's status when a viewer joins or leaves.
- **Sound** (`src/screen-player/audio.ts`): Opus through WebCodecs' `AudioDecoder` (raw PCM also handled), scheduled through Web Audio 60 ms ahead; when the backlog passes 250 ms it is dropped so sound never drifts from the picture. Statistics in `stats.audio`.

### Screen lab (debug builds)

Open it from the Platform checks page (Ctrl+Shift+D, "Open the screen lab"), or start a debug build with `AXIHUB_OPEN_SCREEN_LAB=1`. Each of the two slots picks an adb device and a profile, and has Touch/Mouse, Back, Home, Apps, volume, Rotate, Power, screen off/on, key frame and clipboard buttons, the live picture, and statistics: resolution, codec and acceleration, time to first frame, frames per second received/decoded/drawn, bit rate, decode time, shell-to-page and on-this-PC latency, arrival jitter, round trip, dropped frames.

With `AXIHUB_SCREEN_LAB_AUTO` set to a JSON plan the lab runs it and writes a report to `<AXIHUB_DATA_DIR or %TEMP%>\screen-lab-report.json` (`dev_lab_report`), including CPU use of the app and its web view processes over the measurement window (`dev_cpu_times`):

```json
{ "slots": [ { "device": "adb:<serial>", "profile": "full" }, { "device": "adb:<serial>", "profile": "preview" } ],
  "warmup_s": 3, "measure_s": 10, "volume_test": true, "swipe_test": false, "mouse_test": false,
  "rotate_test": false, "screen_off_test": false, "bench": true }
```

`volume_test` (volume down, then up), `swipe_test` (a short drag in the lower middle, too short to unlock), `mouse_test` (mouse mode, a small pointer move and back, touch mode again), `rotate_test` and `screen_off_test` (off for 2 s, then on) are timed from the input to the next frame drawn. In debug builds a slot's `options.debug_adb_port` points the stream at another adb server, which is how the lab runs against `axihub-fake-device` (see the library's README) without a phone.

### Measurements

Against the fake device streaming real H.264 (ffmpeg `testsrc2`, 1080 x 2400 at 30 fps, High profile, 6 Mbit/s; and 216 x 480 at 15 fps Baseline as the preview stream), both at once, debug build, WebView2 157, 16-core PC:

| | Full (1080 x 2400, 30 fps) | Preview (216 x 480, 15 fps) |
|---|---|---|
| Time to first frame drawn, from `startLiveScreen` | 125 ms | 64 ms |
| Frames received / decoded / drawn per second | 30 / 30 / 30 | 15 / 15 / 15 |
| Decode time (decode call to output), avg / worst p95 | 0.4 / 0.8 ms | 0.4 / 1.2 ms |
| Shell to page | 0.4 ms | 0.3 ms |
| On this PC (socket read to drawn), avg / worst p95 | 3.1 / 7.9 ms | 2.6 / 8.8 ms |
| Dropped frames over 10 s | 0 | 0 |
| Rotation: request to first frame in the new size | 35 ms | |
| CPU over 10 s, both streams | app 0.9 % of one core, web view processes 16.5 % of one core (1.1 % of the machine); idle web view 5.7 % | |

The fake device does no capture or encoding, so its times to first frame are not device numbers.

**On the real devices** (2026-11-14, debug build with the lab's automatic plans, both devices locked; each run started the device's screen and turned it off again at the end, as it had been asleep):

| | Phone, full | Phone, preview | Tablet, full | Tablet, preview |
|---|---|---|---|---|
| Connection | wireless debugging | wireless debugging | USB | USB |
| First frame drawn, from `startLiveScreen` | 1.4 to 3.4 s (2 to 3 s of it is waking from doze) | 1.1 s | 1.0 to 1.1 s | 1.1 s |
| Video | 872 x 1920, H.264 High (`avc1.64002a`) | 218 x 480 (`avc1.64001e`) | 1920 x 1260 landscape (`avc1.42c032`) | 480 x 314 (`avc1.42c029`) |
| Frames per second (decoded = drawn) | 19 on the lock screen, 50 to 66 while it animates | 5 (the lock screen changed little) | 54 to 59 | 15 (the profile's cap) |
| Bit rate | 3.3 Mbit/s | 0.2 Mbit/s | 2.8 Mbit/s | 0.05 Mbit/s |
| Decode time avg / worst p95 | 0.4 / 0.9 ms (hardware) | 0.1 / 0.6 ms | 0.4 / 0.6 ms (hardware) | 0.4 / 0.9 ms |
| On this PC, socket read to drawn, avg / worst p95 | 2.3 / 8.6 ms | 0.9 / 6.6 ms | 2.0 / 6.4 ms | 1.6 / 8.9 ms |
| Arrival jitter against the device clock | 22 ms | 8 ms | 29 ms | 2 ms |
| Dropped frames | 0 | 0 | 0 | 0 |

| CPU over 10 s (16-core PC) | App process | Web view processes | Of the whole machine |
|---|---|---|---|
| Phone full (19 fps) + tablet preview | 1.6 % of one core | 11.4 % of one core | 0.8 % |
| Tablet full (59 fps, 1920 x 1260) + phone preview | 2.0 % of one core | 38.2 % of one core | 2.5 % |

- **End-to-end latency, estimated.** The part on this PC is measured above: about 2 ms on average from the shell reading a packet off the device's socket to the picture being drawn (decode 0.4 ms, shell to page 0.3 ms, the rest waiting for the next animation frame), up to 9 ms at p95. The device's part (rendering, capture, encoding, the USB or Wi-Fi link) could not be isolated: it needs a screen that stays still between inputs, and both devices kept animating (the tablet's lock screen runs at 60 fps). On the phone's lock screen the frame after a volume key arrived 13 to 80 ms after the key was sent, an upper bound for input to picture before the PC's 2 ms. Over Wi-Fi the arrival jitter is 20 to 30 ms.
- **Two devices at once**: every run above streamed both devices together.
- **Beside pop-out windows**: with both devices' live screens playing, both devices were also opened in scrcpy's own viewer window (`screen_start`, what the pop-out uses; windows up in 40 to 90 ms). Both windows stayed open and running, and the live screens kept playing: the tablet's at 54 fps, the phone's at 50 to 60 fps until the phone dozed. So one device can be live in the app and popped out at the same time, and two devices can be popped out side by side.
- **A second viewer** joining the tablet's running stream (which restarts the device's capture) had a picture 182 ms later; neither viewer had decode errors or drops, and HarmonyOS logged no capture error.
- **A sleeping device**: frames stop when a device's screen goes off (the phone dozes about 17 s after being woken on its lock screen). The stream then reports `device_awake: false` within a few seconds (seen on the phone), and true again with the next frame; the player's `status.deviceAwake` follows it. A preview of a sleeping device (the preview profile does not wake it) gets no frames at all and should show "screen off" rather than wait.
- **Sound** from both devices reached the page: every Opus packet decoded (phone 738, tablet 1,312 in about 12 s), no decoder errors, the audio context running. The buffer held about 40 ms from the tablet (USB) and about 240 ms from the phone (Wi-Fi delivers in bursts). Nothing was playing on the locked devices, so only silence and volume-key clicks were carried; whether they were audible on the PC was not checked by ear.
- **Clean shutdown**: after every run, neither device had a scrcpy process, server file, `adb forward` or `adb reverse` left.

## The interface (Tabletop)

The design is **Tabletop**, specified in `../design/tabletop/` (DESIGN.md, `spec/desktop-more.md`, the prototype `index.html` and its screenshots; the folder is kept out of the public repository). [DESIGN.md](DESIGN.md) here points to it and lists where the implementation lives and where it differs.

- **The desk** (home): every device is drawn as itself, from a model spec measured in millimetres (`src/tabletop/models.ts`: OnePlus Ace 3, MatePad 11.5 S, ThinkPad X1 Carbon, a desktop tower with its monitor, and a generic phone, tablet, laptop and desktop for anything else). Size grows with the square root of real size (`pxPerMm = k / sqrt(diagonal)`), so a phone stays a phone next to a monitor. Which drawing a device gets comes from the model its adb facts report (the core has no model field); its face shows real data: the clock, battery, unread notifications as app tiles, the last copy if it came from that device, a file arriving, ringing, its screen in its own window, or a problem. Asleep devices rest on the wall shelf, smaller. A device's notifications lie in front of it as slips (full, compact or a chip, by the room there is). The footprint at the end adds a device. Below 640 px the desk becomes shelves.
- **Sending:** files dragged from the computer onto the window are reported by the shell with their real paths; the device under the pointer lifts, its name tag says what will happen, and on release the files fly into it and its face shows them arriving. The keyboard way: focus a device and press Ctrl+V to send the clipboard, or use its Send button (a file picker). Devices that cannot receive say why.
- **A device's page:** opening a device picks it up off the desk and puts it on the stage (a FLIP flight; going back puts it down in its place). Its live screen starts when the flight lands, with the remote beside it: Touch or Mouse, Back, Home, Recents, volume, Sound on this PC, Keep the screen dark, Own window, Stop. Every state has its own look and words: starting (the face wakes), playing, the device's screen off, the connection lost (retried at 4, 8 and 16 s, with Try now), could not get it back, wireless debugging off, the cable unplugged, "Allow USB debugging?", screen tools not downloaded, another Android tool in the way, a web view that cannot decode (the scrcpy viewer is offered instead), and computers, which have no screen to show. Pointer and keyboard go to the device while it has focus; Escape gives them back (in mouse mode the first Escape releases the captured pointer). Leaving the page stops the session, unless the screen is in its own window. Below the stage, the sheet: actions (send files, send a link, ring), notifications with inline reply and history, the clipboard, files and transfers, and the device's settings.
- **Everything else:** adding a device (nearby, a code, a QR code or a pasted code), incoming prompts (a pairing request, files when asking first is on, links, being rung), notification history with search and app filters, transfers, the activity log (kept for a week in the web view's storage), this PC, Settings (including Ask before saving files, which is `auto_accept` inverted, and the Android connection), the apps' notification modes (read-only), the first run, and the problem states (every one of them on one page in mock mode).
- **Motion** (`src/motion/spring.ts`): springs only, interruptible (a new target starts from the current position and velocity; going back mid-flight flies the device back from where it is). The live screen starts when the pick-up flight lands, so the flight moves a drawing, not a playing video; putting it down flies the desk's drawing back to its place with its face. Reduced motion (the system setting, or Settings › Appearance) swaps movement for short fades.
- **Accessibility:** every action has a keyboard path (drag and drop included), focus is always visible, every control has a label, dialogs trap focus and give it back.
- **Fonts:** Bricolage Grotesque (variable, SIL OFL 1.1), bundled in `src/assets/fonts/`; no network.
- **Window sizes:** the device page puts the remote beside the device from 1100 px and below it under that; the desk becomes shelves below 640 px. The smallest window is 380 × 520.
- **Keyboard:** Ctrl+, opens Settings, Ctrl+Shift+D the platform checks (debug builds), Escape goes back a page (a menu, a dialog, a text field or the live screen takes it first).

### Pop-out windows

A device's screen can move into its own window (Own window on the remote). **The window is AxiHub's own** (a second Tauri web view window, `popout.html`, opened by `src-tauri/src/popout.rs`), not scrcpy's viewer:

- It joins the stream that is already running (the main window stops decoding it first), so the picture does not restart and the device is captured once.
- It has the same remote, input modes and look as the page, a title bar drawn by AxiHub (drag it, Keep on top, Back into AxiHub, Close), and it keeps the device's aspect when resized; each device's window remembers its place (tauri-plugin-window-state). A new one opens beside the last.
- The desk and the device's page show that a screen is in its own window ("Bring forward"); Back into AxiHub hands the stream back to the page, and Close stops it (the page then offers the screen again rather than restarting it by itself). Two or more can be open at once.
- scrcpy's viewer was the other option: it is a separate program with its own look, input handling and window rules, and it starts a second capture of the device. It stays only as the fallback for a web view without WebCodecs.

In a browser (mock mode) pop-outs are drawn as windows inside the page.

Verified with the test copy of the app (debug build, scratch data folder) against `axihub-fake-device` (a fake phone and a fake tablet streaming H.264): both popped out side by side (each window placed beside the last, inside the screen's work area), both playing; the desk and the page showing them as in their own windows; Back into AxiHub resuming on the page; Close stopping the stream; leaving a page stopping its stream. On the real phone (wireless debugging, test copy addressing it through the developer panel): its live screen played on its page, the page showed "Its screen is off" when it dozed, the pointer mode switched, its screen went into its own window and played there, and closing the window stopped the stream with nothing left on the phone. The tablet was in use throughout and was not touched, so two real devices popped out side by side were not run (the fakes stand in for that).

### Screenshots

`docs/screenshots/` holds the mock-data UI only (synthetic devices, names and notifications), named `<screen>-<width>-<theme>.png` with widths `wide` (1280 × 800), `mid` (760 × 820) and `narrow` (390 × 844). Captures of the real-mode app are never published.

## Tests

`pnpm test` runs Vitest:

- `src/api/mock/MockHub.test.ts`: the mock's pairing state machine and the device commands.
- `src/api/mock/phase2.test.ts`: the phase 2 mock: capabilities (a computer is a notification sink only; a hub without phase 2), history paging by `before_seq` without gaps, search and app filter, Off apps never stored and No history apps forgotten on dismissal, offline history, the history apps, `stored` and `present`, silent devices, icons, clearing and expiry, replies and their validation, `unreachable` offline with dismissals delivered on reconnect, backfill not presented as new, a call becoming a missed call, clipboard apply and limits, transfers (clearing finished ones, progress at most four times a second, failure, cancel, a device dropping, folders, accept and decline, numbered names), links, and ring state (started, stopped, silenced there, lost).
- `src/state/store.test.ts`: the event-fed store, including phase 2 loading only when this device's hub implements it, start-up surviving a failed phase 2 load, active notifications and unseen marks, transfers (and clearing finished ones), links, ring state from `ring_state_changed` and history reloads.
- `src/api/mock/MockScreen.test.ts`: the Android screen mock: first use and the download with progress (and a failed one), pairing with a code, a session opening, switching input mode and its window being closed, a device dropping mid-session, restarting for a changed option, saying which device an unrecognised one is, waiting for Allow, the worker (started on the phone, too old on the tablet), the ColorOS grant refusal then success, an adb conflict cleared by a separate port.
- `src/lib/screenLogic.test.ts`: the Screen view's logic: which devices have the view and where it sits, the state shown for every readiness (tools, adb in the way, connect by route, not allowed, not answering, ready, open), how a session ended, the download line, HarmonyOS wording, automatic clipboard in every case, the wireless-debugging grant, pairing codes and addresses.
- `src/screen-player/h264.test.ts`: Annex B splitting (3- and 4-byte start codes), emulation prevention, SPS parsing (profile, level, cropped size; High and Baseline; checked against SPSs written bit by bit by the test), the codec string, the avcC description, and converting key frames (parameter sets and delimiters separated) to the AVC format.
- `src/screen-player/decoder.test.ts` (against a stand-in `VideoDecoder`, since Node has no WebCodecs): waiting for a key frame, configuring from the configuration packet with an avcC description and hardware preferred, frames sent in AVC format, reconfiguring only when the parameters change (rotation), dropping frames and asking for a key frame when the decoder is behind, recovering from a decoder error at the next key frame without insisting on hardware, parameter sets sent inside a key frame, and the Annex B mode.
- `src/screen-player/audio.test.ts`: the sound buffer's scheduling (back to back, restart after running dry, dropping a backlog).
- `src/screen-player/mapping.test.ts`: fitting the picture into the canvas, pointer positions to video pixels in both orientations and outside the picture, wheel deltas to scroll notches with Android's signs, keys to Android key codes and HID usages, meta state, which keys are typed as text (AltGr included), and the shell's binary frame layout.
- `src/lib/viewLogic.test.ts` and `src/lib/phase2Logic.test.ts`: formatting, tab order, state summaries, feature availability from capabilities (core, peer, roles, switched off), device views, drop decisions, day labels and grouping, merging pages and live changes, filters, transfer status and speed, links, routes (resolving a page whose device is gone, where Back leads, which pages share a transition key), logs, errors.
- `src/tabletop/tabletop.test.ts`: the drawings (model names devices report mapped to drawings, generic fallbacks never of another kind, the square-root scale, the glass inside the frame, fitting a box, shadows), face density from the glass size, the desk layout (shelves below 640 px, asleep devices on the smaller shelf, everything inside the window, the footprint last, the phone height cap, staggered placards, slip columns), desk devices from the contract and adb facts (model, system, battery, network), last-seen wording, the last copy, app tiles.
- `src/live/liveStore.test.ts`: live sessions: off, starting, on and the wake; one stream for two opens; a loss retried at 4, 8 and 16 s, then given up, and Try again; failures that waiting cannot fix; stopping on close; pointer mode, keeping the screen dark and the buttons reaching the player; restarting the stream for sound; handing the stream to a pop-out window without stopping it and following the window closing (docked or held).

`cargo test` in `src-tauri` runs the shell's tests: pop-out windows (window labels from device ids, the page's query encoding, placement beside the last window and inside the work area), live screens (the binary frame layout, URL-safe stream ids, allowed origins, the token comparison, parsing every input message, the benchmark's parameters), the Screen feature's logic (the core's addresses as known devices, matching by file, memory, manual choice and address, learning and moving a serial on a file match, routes, readiness in order, facts, window placements that are off-screen) and its settings file; clipboard classification of private and own content, DIB to and from RGBA and PNG (24 and 32 bit, bottom-up and top-down, bit fields, alpha), toast XML (escaping, the reply box, the button limit) and reading back activations, presentation IDs, link filtering, the ring sound's format and that the bundled file matches its generator, the receive folder, and the base64 encoder behind notification icons.
