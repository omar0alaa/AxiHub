# AxiHub for Android

The Android app of AxiHub: a Kotlin and Jetpack Compose shell around the shared Rust core (`core/`, crate `axihub-core`), which it calls through UniFFI. It implements the app contract in [docs/08-app-contract.md](../docs/08-app-contract.md) (phase 1) and the Android column of [docs/09-phase2-contract.md](../docs/09-phase2-contract.md) (phase 2: clipboard, notifications with history, files and links, ring).

**Phase 2 status:** wired to the real core (0.4.0). The app builds with the generated phase 2 types (`dev.axihub.core`), starts the core as a notification source with the MediaStore writer and the Keystore secret store, and `AxiHubSync` calls the hub for every phase 2 command; the core's events reach `SyncController` through `HubController`. The fake gateway and the debug demo are kept for tests and UI work. What ran on the phone, and what did not, is under "Known limits".

- Application ID `dev.axihub`, version 0.4.0 (versionCode 5), minSdk 29, target and compile SDK 36 (the newest platform installed on the build machine).
- arm64-v8a only (both devices are arm64).
- No Google Play Services or Firebase, directly or through dependencies: the Huawei tablet has none. QR codes are encoded and decoded with ZXing core (plain Java) on CameraX frames.

## Building

One command produces the debug APK:

```powershell
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1            # core + bindings + APK
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -Test      # also the unit tests
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -SkipRust  # Kotlin changes only
```

`-SkipRust` reuses the library and bindings already in `app\src\main\jniLibs` and `app\src\main\java\dev\axihub\core` (core 0.4.0 at the time of writing). Run without it after any change in `core\`: the bindings must come from the same build as the library.

Screen renders (optional and slow; Robolectric, test scope only): `gradlew :app:testDebugUnitTest --tests "dev.axihub.ui.ScreenRenders*" -Paxihub.renders=<folder>` draws the main screens in both themes at the phone's and the tablet's sizes on the JVM, with phase 2 on the fake. They are renders, not device screenshots, and are not kept in the repository (the renders made so far showed the author's device names, and the interface is due for a redesign).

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
    │   ├── worker/                The clipboard shell worker (WorkerMain) and the app's client of it
    │   ├── setup/                 Restriction checks and per-brand steps (pure) + system access
    │   └── ui/
    │       ├── MainActivity.kt, AppShell.kt   Adaptive shell: device list (phone) or rail (tablet)
    │       ├── nav/Navigation.kt  Back stack as pure functions
    │       ├── format/            Every string derived from data, feature areas (pure)
    │       ├── theme/             Design tokens (OKLCH, same as the desktop), type, icons
    │       ├── components/        Lamp, buttons, ruled sections, QR code and scanner
    │       └── screens/           Device, this device, add device, prompt, settings, log, setup
    ├── main/res/font/             Hanken Grotesk and JetBrains Mono (variable, OFL)
    ├── main/aidl/                 Compile-time copy of IOnPrimaryClipChangedListener for the worker
    └── test/kotlin/               Unit tests, and the opt-in screen renders
```

The UI never calls the core. Composables read `HubController.state` (and `logs`, `notices`) and call the controller's actions; the controller runs the command on `Dispatchers.IO`, marks it busy in the state while it runs, and reports failures as a snackbar notice.

## Screens

- **Devices** are the top level. On a phone (width under 600dp) the home screen is the rack: the lacquer rail at full width, one slot per device with its lamp and one-line state (this device first), then Add device, Activity log and Settings. A slot opens the device's page; system back returns. On a tablet the rack is a rail on the left with the page beside it: 272dp from 880dp of width, a 80dp icon rail between 600 and 880dp. The open slot takes the page's colour and reaches into it with concave fillets, as on the desktop.
- **Device page:** a fixed head (icon, name, kind, and the actions Send files, Send link, Ring: small buttons on one line on a phone, beside the name only when the page is wide enough), the lamp-led state line, then four views as text tabs on a hairline, as on the desktop:
  - **Overview:** what is going on now: up to three active notifications (with "History"), transfers in progress, the clipboard (last content synced, how this device sends, Send clipboard), status, and what is not built yet. Without a running hub (or with one that lacks phase 2) it opens with "Everyday sync is not running" and keeps Ping in the head. For a device that offers only `status` (the tablet with the phase 1 app) the other views say what it does not offer.
  - **Notifications** (Android devices): search, an app filter (a menu on a phone, a column of its own on a wide page; its apps and counts come from the core's `list_notification_history_apps`), a switch that keeps the device's notifications quiet here (`silent_devices`: still received and kept, not presented), the active ones, then the history grouped by day and paged 50 at a time. Read from this device's own copy, so it works while the source is off; replies and actions then say they need it online, and dismissals are passed on later. Tap a row to open it: the whole text, a reply field, the app's actions, Dismiss.
  - **Files:** choose files (the system picker) or send a link, then transfers: waiting for you (accept, decline), in progress (progress, cancel), recent (open received files, "Clear finished" = `clear_finished_transfers`, which forgets the finished transfers of every device).
  - **Details:** connection with Ping, the capability switches (phase 2 ones included), pairing and unpair.
  A view appears only when it can hold something for that device.
- **This device:** whether the hub runs (with Turn on / Try again); notifications from this device (the notification-access steps, then "Choose apps"); the clipboard on this device (automatic while the worker runs, with Stop the helper; otherwise by hand, with the adb command and "Add the quick-settings tile"); name, device ID, version, own status, what it offers.
- **Apps that notify:** every app that posted here, with its mode (Sync, No history, Off) in a menu.
- **Share sheet ("AxiHub"):** what was shared, how text arrives (clipboard, link or text), then the paired devices; a tap sends. A bottom sheet on a phone, a dialog on a tablet.
- **Quick-settings tile "Send clipboard":** reads the clipboard through a moment of focus and sends it to every device.
- **Ring:** full screen over the lock screen with one Stop button.
- **Add device:** opens pairing while it shows. Nearby devices with Pair (confirmation code), "Scan a QR code" (CameraX + ZXing) and a paste field (autocorrect off) for another device's code, and this device's own code as a QR with its countdown, the text and a copy button. The progress of an outgoing pairing (steps, the six-digit code at the largest size, accept and decline, the outcome) sits on top.
- **Pairing prompt:** any request that needs an answer shows over any page with explicit accept and decline, and never closes by tapping outside. An incoming token request asks "X used this device's pairing code. Pair with it?".
- **Pairing notification:** when the app is not on screen, a high-priority notification shows who is asking and the code, with Decline and "Codes match" (or "Pair") actions that answer without opening the app. Accepting requires an unlocked device (`setAuthenticationRequired`). If the user leaves the app with the pairing page open, pairing stays open for 3 minutes so a request can still reach them this way, then closes.
- **Settings:** device name, run the hub, Clipboard (send copies automatically, put received content on the clipboard), Notifications (show other devices' notifications here, keep history 7/30/90 days or 1 year), Files and links (where received files go, accept without asking, open links right away: the core's `open_links`, off by default), a debug-only Developer section with the demo switch, start at boot, local network only, "If devices cannot find this one" (Restart discovery: rebuilds the core's discovery and the NsdManager browse, connections stay up; Restart the hub: stops the service, waits for the old core to close its connections, starts it again), the background-restriction summary and setup, about.
- **Activity log:** the core's log and this app's own lines, with Share (exports through the core and shares the file) and Copy.
- **Setup** (first run, and from Settings or the "looks restricted" slot): notification permission, battery optimisation, background restriction if set, and the brand steps.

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
- **Debug demo:** Settings > Developer > "Demo data for everyday sync", or `adb shell am start -n dev.axihub/.ui.MainActivity --ez demo true`. Phase 2 then runs against `FakeSyncGateway` filled with sample data for the paired devices; a lilac strip marks every page; nothing is sent, presented, rung or written. Not kept across restarts. Also debug only: `--es theme dark|light|system` (this app only) and `--es open device:<id>:notifications`.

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

### Updating the app on a phone

`adb install -r` keeps the identity (the Keystore-wrapped secret and `paired.json` live in the app's data, which an update does not touch), but the update stops the process. The `MY_PACKAGE_REPLACED` receiver did **not** bring the hub back on the OnePlus (ColorOS 16, phone locked and dozing) on 2026-11-14: no process 45 s after the install, twice. The clipboard worker's wake call does: `adb shell am broadcast -a dev.axihub.action.WORKER_WAKE -n dev.axihub/dev.axihub.worker.WorkerWakeReceiver` (the worker itself survives an update). Then `adb logcat -s AxiHub` shows `starting axihub-core 0.3.0`, `this device offers: ...`, `hub started: ... paired devices: 2` and `everyday sync is ready`.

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
- The hub does not restart by itself after an update on this phone (see "Updating the app on a phone").
- Automatic clipboard sends text only; images go through the share sheet.
- The overnight behaviour on battery (doze, ColorOS sleep optimisation) is not measured by this app; spike S2's keep-alive test is the tool for that.
- Target SDK 36: moving to 37 needs the `ACCESS_LOCAL_NETWORK` runtime permission for mDNS and LAN sockets.
