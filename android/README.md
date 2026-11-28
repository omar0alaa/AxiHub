# AxiHub for Android

The Android app of AxiHub: a Kotlin and Jetpack Compose shell around the shared Rust core (`core/`, crate `axihub-core`), which it calls through UniFFI. It implements the app contract in [docs/08-app-contract.md](../docs/08-app-contract.md) (phase 1) and the Android column of [docs/09-phase2-contract.md](../docs/09-phase2-contract.md) (phase 2: clipboard, notifications with history, files and links, ring).

**Phase 3 status:** wired to core 0.6.0 (texts, calls, media, files browsing and screen as sources and sinks, docs/10); built, unit-tested and rendered on the JVM, not yet run on a device. See "Phase 3" below.

**Phase 2 status:** wired to the real core (0.4.0 at the time). The app builds with the generated phase 2 types (`dev.axihub.core`), starts the core as a notification source with the MediaStore writer and the Keystore secret store, and `AxiHubSync` calls the hub for every phase 2 command; the core's events reach `SyncController` through `HubController`. The fake gateway and the debug demo are kept for tests and UI work. What ran on the phone, and what did not, is under "Known limits".

- Application ID `dev.axihub`, version 0.6.0 (versionCode 7; phase 3 on the Tabletop interface), minSdk 29, target and compile SDK 36 (the newest platform installed on the build machine).
- arm64-v8a only (both devices are arm64).
- No Google Play Services or Firebase, directly or through dependencies: the Huawei tablet has none. QR codes are encoded and decoded with ZXing core (plain Java) on CameraX frames.

## Building

One command produces the debug APK:

```powershell
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1            # core + bindings + APK
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -Test      # also the unit tests
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -SkipRust  # Kotlin changes only
```

`-SkipRust` reuses the library and bindings already in `app\src\main\jniLibs` and `app\src\main\java\dev\axihub\core` (core 0.6.0 at the time of writing). Run without it after any change in `core\`: the bindings must come from the same build as the library.

Screen renders (optional; Robolectric, test scope only): `gradlew :app:testDebugUnitTest --tests "dev.axihub.ui.ScreenRenders*" -Paxihub.renders=<folder>` draws every screen in both themes at the design's phone size (412 x 915 dp, portrait) and tablet size (1280 x 800 dp, landscape) on the JVM, with the demo's synthetic devices and phase 2 on the fake gateway, so they can be laid beside `design/tabletop/screenshots/android/`. `-Paxihub.renders.only=phone-home,phone-device` limits them, `-Paxihub.renders.scale=2` writes 2x files. They are drawn at rest (reduced motion: every spring at its end, the live loops still). They are renders, not device screenshots: no status bar, gesture handle or camera feed. The current set is in `docs/screenshots/`. Phase 3's surfaces (messages, calls, media, files, the screen viewer, the new settings and setup steps) have their own set: `--tests "dev.axihub.ui.Phase3Renders*"`, drawn from synthetic data in `test/kotlin/dev/axihub/ui/PhoneSeed.kt` on `FakePhoneGateway`.

The APK is written to `android\dist\axihub-debug.apk` (and `android\app\build\outputs\apk\debug\app-debug.apk`).

### Release signing

`-Release` builds the release variant instead (`android\dist\axihub-release.apk`): not debuggable, with the debug-only screens and logcat output off. Code shrinking (R8) is **off**: UniFFI's generated Kotlin and JNA look up the native library's functions and callback interfaces by name and by reflection, which shrinking would break unless a keep-rule set was written and tested on a device; the 27 MB native library dominates the APK size anyway.

An APK can only be updated over one signed with the same key, so releases use a dedicated key that is not in the repository. The Gradle build reads four values (`storeFile`, `keyAlias`, `storePassword`, `keyPassword`) from a properties file, found in this order:

1. the file whose path is in the environment variable `AXIHUB_SIGNING_PROPERTIES`;
2. the git-ignored file `android\signing.local.properties`.

```properties
storeFile=C:/Users/<you>/.axihub/signing/axihub-release.jks
keyAlias=axihub
storePassword=...
keyPassword=...
```

If neither file exists (or one is incomplete, or the keystore it names is missing) the release variant is signed with the local debug key instead, so anyone can build from source; such an APK installs, but cannot update, or be updated by, one signed with the real key. The maintainer's key is a PKCS12 keystore made with `keytool -genkeypair -alias axihub -keyalg RSA -keysize 4096 -validity 36500`, kept with its properties file in a folder outside the repository (`%USERPROFILE%\.axihub\signing\`). Never commit a keystore or a properties file; `.gitignore` covers `*.jks`, `*.keystore`, `signing.properties` and `android/signing.local.properties`. Check which key signed an APK with `apksigner verify --print-certs <apk>` (Android SDK build-tools) and compare the SHA-256 digest with the one published with the release.

Needs: Rust with the `aarch64-linux-android` target, `cargo-ndk` 4.x, JDK 17, and the Android SDK with platform 36, build-tools 36.1.0 and NDK 28.2.13676358 (`ANDROID_HOME`, default `%LOCALAPPDATA%\Android\Sdk`). The Gradle wrapper (Gradle 9.6.1, AGP 9.5.1, Kotlin 2.4.21) downloads into the user's Gradle cache on first use. Nothing is installed system-wide.

What the script does, from the repository root:

1. Builds `android\tools\uniffi-bindgen` (UniFFI 0.32.2's generator, pinned to the core's UniFFI version; its own one-crate workspace).
2. Builds the core for the host (`cargo build -p axihub-core --lib`); the bindings are generated from this library, which carries UniFFI's metadata.
3. Generates the Kotlin bindings in library mode into `app\src\main\java\dev\axihub\core\axihub_core.kt`. `core\uniffi.toml` sets the package `dev.axihub.core`; it is found through `cargo metadata`, which is why the step runs from the repository root.
4. Builds the core for Android: `cargo ndk -t arm64-v8a --platform 29 build --profile android -p axihub-core`, with `CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384` for 16 KB-page devices. The `android` profile (root `Cargo.toml`) keeps `panic = "unwind"`, which UniFFI and iroh's Android DNS fallback need. Only `libaxihub_core.so` is copied into `app\src\main\jniLibs\arm64-v8a` (`cargo ndk -o` would also copy iroh's own cdylibs).
5. Runs `gradlew assembleDebug` (and `testDebugUnitTest` with `-Test`). AGP strips the library and stores it uncompressed and 16 KB aligned.

All Rust output goes to `android\.rust-target`, so this build never touches the root `target\` folder that the desktop and CLI builds use. The generated bindings, `jniLibs`, `.rust-target` and `dist` are build products and are ignored by git.

## How the core is embedded

| Step (core/README.md, "Android") | Where |
|---|---|
| `System.loadLibrary("axihub_core")`, then `NativeInit.installContext(applicationContext)` so iroh reads Android's DNS servers | `AxiHubApp.loadNativeLibrary()`, called by the service before `AxiHub.start`. The JNI hook is `dev.axihub.core.NativeInit` (`app\src\main\kotlin\dev\axihub\core\NativeInit.kt`), matching `Java_dev_axihub_core_NativeInit_installContext` in `core\src\android.rs` |
| Foreground service of type `connectedDevice` holding a `WifiManager.MulticastLock`, which calls `AxiHub.start(config, listener, secretStore, statusProvider)` | `hub\HubService.kt` |
| A Keystore-backed `SecretStore` | `hub\KeystoreSecretStore.kt` |
| A `StatusProvider` from BatteryManager and ConnectivityManager, with `statusChanged()` from the battery and network callbacks | `hub\AndroidStatusProvider.kt`, `hub\SystemWatchers.kt` |
| A default-network callback, debounced by 1 s, calling `networkChanged()` | `hub\SystemWatchers.kt` (`NetworkWatcher`) |
| NsdManager browsing `_axihub0._udp`, feeding `addNearbyHint` | `hub\NsdBridge.kt` |
| A notification for every incoming request awaiting confirmation while the app is not on screen | `hub\PairingNotifier.kt`, `hub\PairingActionReceiver.kt` |
| `setPairingOpen(true)` only while the pairing screen is visible | `hub\HubController.kt` |
| `stop()` when the service is destroyed | `HubService.onDestroy` (on a background thread: a graceful close takes a few seconds) |
| `restartDiscovery()` as the user's remedy, with the NsdManager browse restarted too | Settings > "If devices cannot find this one" (`HubController.restartDiscovery`, `HubService` sets `onDiscoveryRestart`) |

The core's blocking UniFFI methods are always called from `Dispatchers.IO`. Its events arrive in batches on the core's own thread through `HubListener.onEvents`; `HubController` reduces them into one immutable `HubState` with an atomic `MutableStateFlow.update`, so no thread hop is needed.

### Secret key storage

iroh needs the raw 32-byte key in memory, so the Keystore cannot hold it directly. An AES-256-GCM key generated in the Android Keystore (alias `axihub-device-key-wrap`, hardware-backed where the device has it, no user authentication so the hub can start at boot) encrypts the secret in `files/axihub/secret_key.keystore` (1 version byte, 12-byte nonce, ciphertext with tag, AAD `AxiHub device secret key v1`). If the file exists but the Keystore key is gone, the store fails loudly and the hub does not start, rather than creating a new identity. Failures are typed (`SecretStoreException.KeyLost`, `Unavailable`, `Failed`, each with a reason), so the core's log and the start error say exactly what happened. App backup is off (`allowBackup="false"`), so the wrapped key is never restored to another device without its Keystore key.

## Structure

```
android/
├── build-apk.ps1                  One-command build
├── tools/uniffi-bindgen/          UniFFI binding generator (pinned 0.32.2)
└── app/src/
    ├── main/kotlin/dev/axihub/
    │   ├── AxiHubApp.kt           Process-wide objects; app-on-screen tracking; native library load
    │   ├── core/NativeInit.kt     The JNI hook (the generated bindings sit next to it in main/java)
    │   ├── hub/                   Everything that is not UI
    │   │   ├── HubController.kt   The one state holder between UI and hub (actions + StateFlow)
    │   │   ├── HubState.kt        Immutable UI state and the pure event reducer
    │   │   ├── CoreGateway.kt     The contract's commands as an interface (fakeable in tests)
    │   │   ├── HubService.kt      Foreground service that owns the core
    │   │   ├── KeystoreSecretStore.kt, AndroidStatusProvider.kt, NsdBridge.kt, SystemWatchers.kt
    │   │   ├── Heartbeat.kt       Detects the system freezing the app while the device is awake
    │   │   ├── PairingNotifier.kt, PairingActionReceiver.kt, BootReceiver.kt, AppPrefs.kt
    │   │   ├── DeviceFiles.kt     axihub-device.json and the worker handshake file
    │   │   ├── WirelessDebugging.kt  Turns wireless debugging back on (with WRITE_SECURE_SETTINGS)
    │   ├── sync/                  Phase 2 (no UI); its types are the generated ones in dev.axihub.core
    │   │   ├── SyncSupport.kt     Caps, ContentItem, ContentReader/ContentLease, patch helpers, TransferState.isFinal
    │   │   ├── SyncGateway.kt     Phase 2 commands as an interface, UnavailableSync
    │   │   ├── AxiHubSync.kt      The real gateway (calls the hub) and ContentSource (the core's TransferSource)
    │   │   ├── FakeSyncGateway.kt A phase 2 core in memory (tests and the debug demo)
    │   │   ├── SyncController.kt  The phase 2 state holder; SyncPlatform is its Android side
    │   │   ├── SyncState.kt       State, reducer, history logic (pure)
    │   │   ├── Features.kt        Availability per device and the device page's tabs (pure)
    │   │   ├── NotificationRules.kt  What is forwarded (pure)
    │   │   ├── NotificationListener.kt  The listener service, actions and replies
    │   │   ├── SinkNotifier.kt, SyncActionReceiver.kt  Other devices' notifications here
    │   │   └── AndroidClipboard.kt, Ringer.kt, TransferIo.kt (AndroidTransferIo), AndroidSyncPlatform.kt
    │   ├── screen/                Screen without debugging: capture, encode, accessibility input, viewer (docs/screen-engine.md)
    │   ├── worker/                The clipboard shell worker (WorkerMain) and the app's client of it
    │   ├── setup/                 Restriction checks and per-brand steps (pure) + system access
    │   └── ui/                    The Tabletop interface (design/tabletop, spec/android.md)
    │       ├── MainActivity.kt, AppShell.kt  One stack of places, shared-element pick-up, predictive back
    │       ├── Env.kt             What every page needs; faces from live data; the pick-up modifiers
    │       ├── Demo.kt            The debug demo's synthetic desk
    │       ├── ShareActivity.kt, ShareTargets.kt, RingActivity.kt, ClipboardSendActivities.kt
    │       ├── nav/Navigation.kt  Destinations and the back stack as pure functions
    │       ├── format/            Every string derived from data (Format, Words), feature areas
    │       ├── theme/             Tokens (both themes), Bricolage type scale, springs, icons
    │       ├── device/            The device-drawing system: model specs in mm, drawings, faces, the desk band
    │       ├── components/        Buttons, switch, segmented, chips, fields, cards, slips, sheet, dialog, snackbar, QR
    │       └── screens/           Home, device, details, history, add a device, setup, settings, ...
    ├── main/res/font/             Bricolage Grotesque (variable: opsz, wght; OFL), latin subset
    ├── main/aidl/                 Compile-time copy of IOnPrimaryClipChangedListener for the worker
    └── test/kotlin/               Unit tests, and the opt-in screen renders
```

The UI never calls the core. Composables read `HubController.state` (and `logs`, `notices`) and call the controller's actions; the controller runs the command on `Dispatchers.IO`, marks it busy in the state while it runs, and reports failures as a snackbar notice.

## Screens

The interface is the **Tabletop** design (`design/tabletop/DESIGN.md`, `design/tabletop/spec/android.md`): your devices stand on a desk, each drawn as the object it is, and each carries a *face*, dark glass showing only what AxiHub knows about it (battery, network or relay, unread notifications, the last thing copied on it, a transfer, when it was last seen). The app never imitates a device's own screen. Devices are the top level: home is the desk, and opening a device picks it up.

- **Theme** (`ui/theme`): the design's tokens in both themes (wall, desk, paper, ink, one accent, the live green, the devices' materials, glass), following the system or forced in Settings > Appearance; Bricolage Grotesque at six sizes, each style with its own optical size; 4 dp spacing; pill controls and 8/12/18/22/28 dp radii; the springs `snappy`, `smooth`, `bouncy`, `gentle` and `drag` as Compose specs (`Springs`); reduced motion when the system's animator or transition scale is 0, and then every spring jumps to its end and travel is a 150 ms crossfade.
- **Device drawings** (`ui/device`): each device is composed from a spec measured in millimetres (frame, bezels, radii, punch-hole or camera, side buttons, a laptop's base and camera bar, a monitor's stand and tower) and drawn on a Canvas at a scale that grows with the square root of its real size. Known models: OnePlus Ace 3, Huawei MatePad 11.5 S, ThinkPad X1 Carbon, a desktop with a 27" monitor; every kind has a deliberate generic drawing. The core reports no model for other devices, so the drawing is chosen (`Models.select`, tested) from the user's own choice (a device's details page, "How it is drawn"), this device's Android build model, words in the device's name, then the kind's generic drawing. Faces have four densities, chosen from the glass size, and the states idle, connecting, asleep, drop and refuse (share sheet), receiving, sent and ringing (`FaceLogic`, tested).
- **Home**: the desk band with this device first, then the computers, the other phones and tablets, the asleep ones, and the footprint ("Add") at the end of the row. On a phone, a card per device under it (state, latest copy, and one action: send my clipboard to a computer, ring a phone or tablet) and "Just now"; on a tablet (landscape, 840 dp and wider), placards on the band and two columns: the phone's notifications now, with reply, and "Just now". Hub off or failed, AxiHub restricted in the background, and no devices yet are said plainly, with the fix.
- **A device**: the device large on a slice of desk (it flies there from the desk as a shared element on the `gentle` spring; system back puts it down, and predictive back drives that), its name and state, four tiles (send a file, send the clipboard, send a link, ring; while ringing the tile turns ink and the object rocks), its notifications with reply, copy code and dismiss (for a device that is a source), the clipboard both ways, its files, its status. Asleep: a note, and the tiles disabled with "Needs it awake". On the tablet the device stands in a 440 dp pane. **Details** (the ⋮ button): connection with Ping, the capability switches, "Keep its notifications quiet here", how it is drawn, its key, Unpair.
- **Notification history**: search, app chips with counts, day groups with sticky headers, read-only items ("· not cleared yet"), paged, "Clear this copy". It reads this device's own copy, so it works while the source is away, and says so. This device's own history is reachable from This phone.
- **Add a device**: the camera leads (CameraX and ZXing, no Google services); the brackets spring onto a found code (with a haptic), then the pairing session drives the page: compare the six digits (each settles in turn), wait for the other side, and the new device drops onto the desk. The sheet also offers the pairing text, this device's own code as a QR (for another phone or tablet), and computers found on this Wi-Fi, each with Pair.
- **Incoming**: a pairing request comes over any page as a full-screen prompt with the code, Decline and Accept (and as a notification when the app is not on screen, as before). A file asking to be saved (only with "Ask before saving received files" on) is a dialog with Decline, Save, and "Save files automatically from now on". Being rung is a dark full-screen page with the bell, over the lock screen; Stop or a volume key stops it.
- **Share sheet**: "Send to device", and a Direct Share shortcut per awake device (`ShareTargets`); a sheet with the desk of devices ("Drop to send" on those that can take it, the reason on those that cannot). The target's face then shows the progress and "Sent".
- **This phone** (tap this device on the desk): its face, its name, what it shares, what it received today, its key. **Settings**: this device, clipboard (and the optional clipboard helper), notifications (send them, app by app, show others', how long history is kept), files and links (where they go, ask before saving, open links), appearance, staying connected (battery, auto launch, AxiHub's own notifications, keep running, start after a restart; each with a status mark that opens its setup step), connection (local network only, restart discovery, restart AxiHub, the activity log), the debug demo, about. **App modes**: Sync, No history or Off for each app. **Transfers**: every transfer with every device. **Activity log**: with Copy and Share.
- **First run**: welcome, notification access, battery, auto launch, the same Wi-Fi, then "Now find your computer". Each step says what you get, why, the setting in the system's own words (ColorOS and HarmonyOS have their own), one button that opens it, and checks again when you come back.
- **Accessibility**: 48 dp targets, one heading per screen, each device on the desk is one TalkBack node with its face in words, live regions for snackbars, progress and the ring screen, the pairing code read digit by digit, face text capped at 1.3x font scale (the band hides its placards from 1.3x; the cards name every device).

## Phase 2

### How it is wired

- `CoreGateway` extends `SyncGateway` (every phase 2 command). `AxiHubGateway(hub, sync)` delegates phase 2 to `AxiHubSync(hub, app.transferIo)`, which calls the hub's method of the same name (`syncAvailable = true`). `UnavailableSync` (fails every command with one sentence) and `FakeSyncGateway` stay for tests, previews and the demo.
- `HubService` starts the core with `notificationSource = true`, the Keystore `SecretStore` (the history's encryption key is derived from the secret it protects) and `defaultReceiveDir = <data_dir>/received` (only the built-in writer's folder; Android receives through MediaStore), then calls `setTransferWriter(app.transferIo)`. Before starting it, `AndroidTransferIo.discardStale()` deletes the partial files of transfers a previous process left (the core keeps no transfers across a restart, so nothing can resume them).
- Events: the core's `HubListener` is `HubController`. After reducing a batch it hands the whole batch to `HubController.syncEvents` (set in `AxiHubApp.onCreate` to `SyncController.onCoreEvents`), which keeps phase 2's ten event types, so the paired list is current when phase 2 looks up a name. While the demo runs, `onCoreEvents` ignores the core's events.
- `SyncController` presents another device's notification exactly when the core says `present`, withdraws the presentation when the item is `dismissed`, and reloads history views on `notification_history_changed`. `ring_state_changed` drives "ringing" on the device page; a ring this device plays and ends by itself (Stop, or the 5-minute limit) is reported with `ring_ended`; `ring_stopped` from the requester is not reported back.
- Sending: the picker or the share sheet opens each item as a file descriptor at once (`AndroidTransferIo.register`), `AxiHubSync.sendContent` calls `send_streams` with a `ContentSource` (the core's `TransferSource`, which addresses items by position and may read from any offset for a resume), and `SyncController` keeps the descriptors open (`ContentLease.bind`) until the transfer's final `transfer_changed`, then closes them. The core has no "done with the item" callback, so this is the only release point.
- Receiving: `AndroidTransferIo` implements the core's `TransferWriter` (`begin` returns the resume offset of a pending MediaStore item, `finish` clears `IS_PENDING` and returns the content URI for `saved_paths`, `abort(discard)` deletes it); errors are `FileAccessException.Failed` with the reason.
- Availability per device (`Features`, mirroring desktop/src/lib/features.ts): this device's hub implements the capability (`syncAvailable` and `get_self().capabilities`), the other device offers it, and it is not switched off for that device.
- `SyncController` sits beside `HubController` with the same threading rules. `HubService` attaches the gateway to both and detaches both. The generated patch records have no defaults, so the app builds them with `Patches.clipboard/notifications/files`.
- **Debug demo:** Settings > Developer > "Demo desk", or `adb shell am start -n dev.axihub/.ui.MainActivity --ez demo true`. The desk then shows synthetic devices (Study PC, MatePad tablet or Pixel phone, Linux laptop asleep) and phase 2 runs against `FakeSyncGateway` with sample data; nothing is sent, presented, rung or written, and phase 1 commands on the synthetic devices are refused with a note. A "Demo" pill in the home app bar turns it off. Not kept across restarts. Also debug only: `--es theme dark|light|system` (this app only) and `--es open device:<id>` (any `Destination` code).

### Clipboard

- **Automatic (the shell worker):** `dev.axihub.worker.WorkerMain`, ported from spike S4 and tidied (no UNIX-socket probe, no Shizuku). A computer starts it with
  `adb shell 'CLASSPATH=$(pm path dev.axihub | head -n1 | cut -d: -f2) nohup app_process / --nice-name=axihub-worker dev.axihub.worker.WorkerMain >/dev/null 2>&1 &'`
  (`WorkerProtocol.START_COMMAND`, checked by a test). It listens on 127.0.0.1:47321 and accepts only this app (`WorkerAuth`): the caller's uid from /proc/net/tcp must be the app's (from `pm list packages -U`) and the token must match the handshake file the app writes to `/sdcard/Android/data/dev.axihub/files/worker-handshake.json`. When one of the two cannot be read, the other decides; when neither can, nobody gets in. A second copy exits because the port is taken. Its log is `/data/local/tmp/axihub-worker.log` (types, lengths, never contents).
- **Waking the app** (spike S4's defect: it started a service that is not exported to the shell user): the worker sends `am broadcast -a dev.axihub.action.WORKER_WAKE -n dev.axihub/dev.axihub.worker.WorkerWakeReceiver` at start, and when a copy arrives while no app is connected (it keeps only the newest). The receiver is exported but requires `android.permission.DUMP`, which the shell user and the system hold and other apps cannot.
- **App side:** `WorkerClient` (runs with the hub service) connects when a worker is there, backs off to once a minute when not, connects at once on the wake broadcast, and pings every 15 s. Text copies go to `SyncController.clipboardLocalChanged`; content AxiHub itself applied (marked `dev.axihub.extra.APPLIED`) is skipped; images are not sent automatically (share them instead).
- **Sensitive** (`android.content.extra.IS_SENSITIVE`): never handed to the gateway, from any path.
- **Manual path:** the tile, the share sheet, and the device page's Send clipboard.
- **Writing:** received content is written from the app process while the foreground service runs (`AndroidClipboard`); images through this app's FileProvider.

### Notifications

- Source: `AxiNotificationListener` forwards posted and removed notifications (title; text, with chats read as their last messages; time; app name; a 96 px app-icon PNG; actions with their reply flag). `NotificationRules` skips ongoing, service, group-summary and local-only notifications, the media, progress, call and system categories, empty ones, this app's own and its presentations (marked `dev.axihub.extra.PRESENTATION`). `ForwardTracker` drops re-posts with unchanged content. Actions and replies run on the real notification (`RemoteInput`); a dismissal from elsewhere cancels it. Changes made before the core is ready are queued (up to 100) and handed over on attach.
- Setup: Android 13+ treats notification access as a restricted setting for sideloaded apps. Setup and This device lead through App info > ⋮ > Allow restricted settings, then the access screen, and detect both results when the user comes back (`AppOpsManager` op `android:access_restricted_settings`, `getEnabledListenerPackages`). On the phone on 2026-11-14 that op read `default; rejectTime=+1h16m ago`, so the restriction applies there.
- Sink: `SinkNotifier`: one channel per source device ("From Pixel phone", in the group "Your other devices"), one notification group per device with a summary, header "AxiHub · <device> · <app>", reply (RemoteInput), up to two more actions, dismissal through the delete intent; withdrawn when dismissed elsewhere; never for backfill; nothing while "Show other devices' notifications here" is off.

### Files, links, ring

- `AndroidTransferIo` is the Kotlin side of the core's callbacks: shared items are opened as file descriptors the moment they are chosen, so the share grant cannot lapse mid-transfer (read through `ContentSource`, the core's `TransferSource`), and received files go through the core's `TransferWriter` (MediaStore Downloads/AxiHub, pending until complete, never overwriting, resumable per transfer and item). Names are sanitised (`FileNames`, tested; the core sanitises them too).
- Received files: a notification that opens the file (one file) or the device's Files tab. Progress notifications with Cancel; incoming offers with Accept and Decline when auto-accept is off.
- Links open in the browser while AxiHub is on screen (if "Open links right away", the core's `open_links`, is on; it is off by default); otherwise they wait in a notification with Open and Copy. Short text: a notification with Copy.
- Ring: the alarm stream at full volume (restored afterwards), vibration, a full-screen-intent notification with Stop, and `RingActivity` over the lock screen. It stops on Stop (then `ring_ended`), on `ring_stopped`, or after 5 minutes (then `ring_ended` too).

### Device identity file

`/sdcard/Android/data/dev.axihub/files/axihub-device.json` (`getExternalFilesDir(null)`): `{"device_id": "<64 hex>", "name": "<name>", "app_version": "0.3.1"}`, rewritten atomically whenever the name or ID changes, once the hub has run. Nothing secret.

### Wireless debugging

The manifest declares `WRITE_SECURE_SETTINGS`, which a computer can grant once over adb (`pm grant dev.axihub android.permission.WRITE_SECURE_SETTINGS`). With it, when the device is on Wi-Fi (at hub start and on every network change) the app sets `adb_wifi_enabled` to 1 if it was 0, and logs it. Without the grant it does nothing.

### Updating the app on a phone, and coming back by itself

`adb install -r` keeps the identity (the Keystore-wrapped secret and `paired.json` live in the app's data, which an update does not touch), but the update stops the process. On the OnePlus (ColorOS 16, phone locked and dozing) on 2026-11-14 the `MY_PACKAGE_REPLACED` receiver did **not** bring the hub back: no process 45 s after the install, twice.

**Found:** the update receiver started the hub only with "Start at boot" on, and that switch was off on this phone (`start_at_boot=false` in its preferences), so after an update the receiver ran and did nothing. It now restarts the hub after an update whenever the hub is switched on. **Verified on the phone on 2026-11-14 (locked, dozing):** installing 0.5.0 over 0.3.1 with `adb install -r`, the receiver ran 6 s after the install (`replaced_seen_at` recorded), the hub started, read its identity and both pairings, and was online with the PC and the tablet within a second.

ColorOS can also hold such broadcasts back: its startup manager ("Auto launch") is known to block the broadcasts and job runs that would start the process of an app not switched on there (vendor behaviour, not documented by OPPO), and HarmonyOS does the same under App launch › Manage manually. There is no API to read or change either setting. So the app also:

- **Setup covers it and detects it.** First run has an "auto launch" step (ColorOS: Auto launch; HarmonyOS: App launch, manage manually, all three switches) that opens the vendor screen directly where it can and says what to switch on. Since the setting cannot be read, the app records every arrival of `BOOT_COMPLETED` and `MY_PACKAGE_REPLACED` (`StartEvidence` in `AppPrefs`) and compares them with the last boot (`elapsedRealtime`) and the last update (`PackageInfo.lastUpdateTime`) (`setup/AutoStart.kt`, tested). An update or a restart the receiver never saw means the system held AxiHub back: home, Settings › Staying connected and the setup step then say "AxiHub could not start by itself" with the reason and the fix. A start it did see proves the setting is on, so the step is marked done without asking.
- **An update restarts the hub whenever it was switched on** (before, only with "Start after a restart" on).
- **A watchdog job** (`hub/HubWatchdog.kt`): a persisted periodic JobScheduler job, every 15 minutes, starts the hub when it should run and does not. It also covers the system stopping the service. Android 12+ lets a job start a foreground service only when AxiHub is exempt from battery optimisation (setup asks for that); ColorOS may still refuse to run the job while auto launch is off.
- **The clipboard helper wakes the app.** The shell worker (started from a computer) survives an update. It now sends its wake call (the broadcast only the shell user may send, which starts the hub) 10 s, 40 s and 2 min after the app's connection ends, then every 10 min while no app is connected. This is the path that brought the hub back after an update on the OnePlus when sent by hand; a worker started from an older build does not have the loop until it is started again.

What cannot be fixed from inside the app: with Auto launch off, ColorOS decides; nothing an app can do starts its process after an update or a reboot until the user opens it (or a computer sends the wake call over adb). The user has to switch Auto launch on once; the app now says so, and shows when it has seen it work.

To check after an install: `adb logcat -s AxiHub` shows `starting axihub-core …`, `hub started: … paired devices: N` and `everyday sync is ready`.

## Phase 3

Every phone source is off until the user switches it on in Settings; its permissions are asked at that moment, never at install, and the hub restarts with the new start flags (`source\SourceAccess.kt`, `StartFlags`).

| Source (this phone) | Where | Notes |
|---|---|---|
| Texts | `source\SmsSource.kt`, `SmsLogic.kt` | Newest-first import in batches of 500, resumable (`ImportCursor` in prefs); a content observer catches new, changed and deleted messages; sends through `SmsManager` (per SIM on API 31+) with sent and delivered results; MMS as text plus attachment count. A non-default SMS app cannot mark messages read on the phone, so a mark-read request is acknowledged without changing the phone (the sink still clears its own unread count). Contact names when Contacts is allowed |
| Calls | `source\CallSource.kt`, `CallLogic.kt` | Call state from `ACTION_PHONE_STATE_CHANGED` (number with `READ_CALL_LOG`); answer and hang up with `ANSWER_PHONE_CALLS`; silence by muting the ring stream (needs Do Not Disturb access); dial with `TelecomManager.placeCall` and the chosen SIM; call log synced with deletions. Hold, swap and keypad tones are not possible for an app that is not the dialler, and are refused in words |
| Media | `source\MediaSource.kt`, `MediaLogic.kt` | Media sessions through the notification listener, at most 4 updates a second, art as JPEG up to 512 KB, commands and the music volume |
| Files | `source\SharedStorage.kt`, `StoragePaths.kt` | With all files access: internal storage and SD cards, without `Android/data` and `Android/obb`; without it (and always on Android 10): photos, videos and music through MediaStore. Every path is resolved with links followed and must stay inside its root |
| Screen | `screen\ScreenBridge.kt` | The screen engine wired to the core per docs/screen-engine.md; the "being viewed" bar on every page with Stop |

Sinks: the device page has papers (Overview, Messages, Calls, Files; a switcher in the app bar on the tablet, rows that drill down on the phone), the incoming-call surface and notification (this device carries no call audio, and says so), the in-call controls and dial pad, what is playing, a files browser with thumbnails, upload and copy here, and the screen viewer. Logic is in `sync\PhoneState.kt` and `sync\PhoneController.kt` (pure, tested with `FakePhoneGateway`); system notifications in `sync\AndroidPhonePlatform.kt`. While a phone's texts or calls are shared, its messaging app's and dialler's notifications are left out of its current notifications (`get_phone_apps`; history keeps them). Files picked for an upload are copied to `cache/upload` and deleted when the transfer ends; leftovers are swept at start (`sync\UploadCache.kt`). The debug demo (Settings › Developer › Demo desk) fills phase 3 with synthetic texts, calls, players and folders (`ui\PhoneSeed.kt`).

Restricted settings: on Android 13+ a sideloaded app is blocked from notification access and accessibility, and on Android 15+ also from the SMS permissions, until the user opens App info › ⋮ › "Allow restricted settings" (the menu item appears only after a blocked request). ColorOS keeps this in App info, sometimes further down; it also has its own "Send SMS" permission (Allow / Ask / Forbid) that can stop sending. HarmonyOS 4.3 (Android 12 base) has no restricted settings. The setup steps say this where it applies (`ui\screens\SourceSetup.kt`).

The Wi-Fi name (`LocalStatus.wifi_name`) is read only if Android hands it over without a location permission, which in practice it does not; AxiHub does not ask for location to show it.

## Screen without debugging (engine)

`dev.axihub.screen` is the Android engine for docs/10's "Screen without debugging": as a source, the consent prompt, a `mediaProjection` foreground service with the "Screen is being viewed by …" notice, H.264 (and optionally Opus) packets in the contract's form, and the accessibility service "AxiHub screen control" for touches, keys and text; as a viewer, a decoder, Opus playback and a Compose view. It is wired to the core in phase 3 (`screen\ScreenBridge.kt`) and placed in the Tabletop UI (`ui\screens\ScreenViewer.kt`), and has not run on a device. Debug builds have a loopback lab that runs both ends on one device: Settings › Developer › "Screen engine lab", or `adb shell am start -n dev.axihub/dev.axihub.screen.lab.ScreenLabActivity`. Design, per-version behaviour, permissions, limits and the device test plan: [docs/screen-engine.md](docs/screen-engine.md).

## Background setup per brand

The hub has to keep running when the app is not on screen. On 2026-11-13 ColorOS froze the test app (cgroup freezer) with its foreground service running and the screen on, until the battery and auto-launch settings were changed. The app detects what it can and says plainly when it looks restricted:

| Detected | How |
|---|---|
| Notifications off, or the pairing channel muted | `NotificationManagerCompat.areNotificationsEnabled`, `POST_NOTIFICATIONS`, channel importance |
| Battery optimisation on | `PowerManager.isIgnoringBatteryOptimizations` |
| Background use restricted by the user | `ActivityManager.isBackgroundRestricted` |
| The system froze the app while the device was awake | `Heartbeat`: a 5 s tick compares `uptimeMillis` (stops in deep sleep, runs while frozen) with `elapsedRealtime`. A late tick with a large uptime gap is a freeze, not sleep. Reported for 24 hours |

Brand steps cannot be read by an app, so the user marks them done:

| System | Step | Direct link (tried in order, then App info) |
|---|---|---|
| ColorOS (OPPO, OnePlus, realme) | Allow auto launch | action `com.oplus.battery.permission.startup.StartupAppListActivity`; `com.oplus.battery/com.oplus.startupapp.view.StartupAppListActivity` (both present on the Ace 3, ColorOS 16.0.5); older `com.coloros.safecenter` / `com.oplus.safecenter` screens |
| ColorOS | Allow background activity (App info > Battery usage) | App info |
| ColorOS | Lock AxiHub in recent apps | none (instructions) |
| HarmonyOS (Huawei, Honor) | App launch: switch off Manage automatically (manage manually: auto-launch, secondary launch, run in background on) | `com.huawei.systemmanager/.appcontrol.activity.StartupAppControlActivity`, then `.startupmgr.ui.StartupNormalAppListActivity` (both present on the MatePad, HarmonyOS 4.3) |
| HarmonyOS | Lock AxiHub in recent apps | none |

Whether each vendor screen opens for a third-party app (it may not be exported) was not tried on the devices; the app falls back to App info when it does not.

## Testing hooks

- Debug builds mirror every line of the activity log (the core's and the app's own) to logcat under the tag `AxiHub` (`hub\LogcatSink.kt`): `adb logcat -s AxiHub`. Release builds do not write to logcat.
- The core logs an `[mdns] summary:` line a minute after discovery starts and every five minutes, and a `[mdns] self-check:` warning if it had to rebuild discovery.

- `adb shell am start -n dev.axihub/.ui.MainActivity --es token axihub0:...` (debug builds) opens Add device with the token in the paste field.
- `axihub-cli` from the root workspace acts as the other device (`run --open --yes`, `pair`, `offer`, `accept`, `ping`, `unpair`).
- The clipboard worker can be started by hand with the command above; `adb shell cat /data/local/tmp/axihub-worker.log` shows its log and `adb logcat -s AxiHub` the app's side. `adb shell am broadcast -a dev.axihub.action.WORKER_WAKE -n dev.axihub/dev.axihub.worker.WorkerWakeReceiver` sends the worker's wake call by hand.

## Known limits

- English only.
- **Run on the phone (2026-11-14, locked, no one tapping):** update over 0.2.1 keeping identity and pairings; core 0.3.0 starts with the Keystore store, offers status, clipboard, notifications, files, link and ring as source and sink; the history database is created; the tablet reconnects; every phase 2 settings call the controller makes at start succeeds against the real core; the clipboard worker connects. **Compiled and unit-tested only:** the notification listener (access is not granted), presenting and replying to notifications, sending and receiving a file (the MediaStore writer and the descriptor reader), links, ring, the share sheet, and a change of the clipboard (the shell offers no way to set it: `cmd clipboard` has no implementation on this build). Nothing phase 2 was exchanged with another device: the tablet runs the phase 1 app and the PC did not answer during the run.
- On ColorOS and HarmonyOS the hub comes back by itself after an update or a restart only with Auto launch (App launch) switched on; the app detects and says when it was held back (see "Updating the app on a phone, and coming back by itself").
- Automatic clipboard sends text only; images go through the share sheet.
- The overnight behaviour on battery (doze, ColorOS sleep optimisation) is not measured by this app; spike S2's keep-alive test is the tool for that.
- Target SDK 36: moving to 37 needs the `ACCESS_LOCAL_NETWORK` runtime permission for mDNS and LAN sockets.
