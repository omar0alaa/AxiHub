# AxiHub

AxiHub makes your devices work as one system, whichever company made them.

Copy text on your computer and paste it on your phone. See your phone's notifications and text messages on your computer or tablet, reply to them there, and look back through them later. Answer the phone's calls from the computer, control what is playing on any device, browse the phone's photos and files, send a file or a link in one step, make a lost phone ring, and use an Android phone's screen inside the AxiHub window.

Apple, Samsung and Huawei each offer something like this, but each version stops at the edge of that company's own products. If your computer runs Windows or Linux and your phone and tablet come from different brands, you get none of it, or a partial version tied to one brand. AxiHub does the same job for devices from any ecosystem. Every device is an equal member, there is no account and no server, and your devices connect to each other directly over encrypted connections.

It runs on Windows and Android today. Linux is next, and macOS and iOS may follow. Website: [axihub.openbit.space](https://axihub.openbit.space).

![The desk: every paired device, drawn as the object it is, with its battery and what is new on it](desktop/docs/screenshots/home-5-devices-wide-light.png)

![A phone's page on the computer: its screen live inside the window, its notifications beside it](desktop/docs/screenshots/device-live-wide-light.png)

*Both pictures show the desktop app's built-in demo data.*

## Status

AxiHub is early. I build it in the open, one phase at a time, and so far it runs on my own devices: a Windows 11 PC, an Android 16 phone running ColorOS, and a Huawei tablet running HarmonyOS 4.3. It has not been tried on much else yet. The network protocol is still unstable, so a new version may not work with an older one.

**Version 0.6.0 is a preview.** Everything it adds (text messages, calls, media, browsing storage, the screen without developer options) was built while no phone was at hand: it has been run against a simulated phone (`axihub-cli simulate phone`), in unit tests and in rendered screens, but not yet on a real phone or tablet. Expect rough edges there; the [device test plan](docs/11-device-test-plan.md) is what comes next. Everything that worked in 0.4.0 keeps working with 0.4.0 devices.

| Feature | Windows | Android | Linux | macOS, iOS |
|---|---|---|---|---|
| Pairing, and each device's status (online, battery, network, direct or relayed) | Works | Works | Untested | Not started |
| Shared clipboard (text and images) | Works | Built, with limits [1] [2] | Placeholder | Not started |
| Notifications with reply, dismiss and a searchable history | Works (shows them) | Built [1] (sends and shows them) | Placeholder | Not started |
| Send files and links | Works | Built [1] | Untested | Not started |
| Ring a device | Works | Built [1] | Placeholder | Not started |
| See and control an Android device's screen with developer options (adb) | Works, inside the app [3] | Works (as the device being viewed) | Untested | Not started |
| See and control an Android screen without developer options | Built [4] | Built (as the device being viewed, and the tablet as viewer) [4] | Untested | Not started |
| Text messages (SMS) with history, sent through the phone | Built [5] | Built (the phone sends them; any device shows them) [5] | Untested | Not started |
| Calls: ringing, answer, decline, dial, call history | Built [6] | Built (the phone's calls; the tablet shows them) [6] | Untested | Not started |
| Call sound through the computer | Built, not in the installer yet [6] | n/a | Planned | Not started |
| Media control (what is playing, play, pause, skip, volume) | Built | Built | Untested | Not started |
| Browse another device's photos and files, copy and upload | Built | Built | Untested | Not started |

What the words mean:

- **Works:** built and checked end to end on real devices.
- **Built:** in the app, wired to the shared core and covered by tests, but not yet checked end to end between real devices.
- **Untested:** the code is written to build on that platform, but has never been built or run there.
- **Placeholder:** the interface exists; the platform code behind it has not been written.
- **Planned:** on the [roadmap](docs/06-roadmap.md); not started.

Notes:

1. The Android app has every everyday-sync feature wired to the shared core, with unit tests, and the core starts with all of them on a real phone. Between real devices, only one of them has been seen working so far: text copied on the Windows PC arriving on the Android phone. On Windows they were checked end to end against the command-line client (`axihub-cli`) running as a second device.
2. Android does not let apps read the clipboard in the background. To send copies from Android automatically, a computer starts a small helper on the phone over USB or wireless debugging; it handles text only. Without it, you send the clipboard by hand from a quick-settings tile, the share menu or the app. Content sent to Android is applied automatically.
3. The screen is decoded and shown inside the AxiHub window (or in its own window when you pop it out), with a switch between touch input and mouse input. It uses [scrcpy](https://github.com/Genymobile/scrcpy)'s server over adb, so it needs USB debugging or wireless debugging turned on in the device's developer options. Wireless debugging needs Android 11 or later and does not exist on HarmonyOS, so a Huawei tablet needs a cable for this route.
4. The other route needs no developer options: the phone captures its own screen after Android's consent prompt, which someone at the phone has to accept every time, and takes touches through an accessibility service you switch on once. It stops when the phone locks, protected apps show black, and there is no real mouse or keyboard.
5. AxiHub reads and sends texts with the SMS permission; it is not your messaging app and changes nothing in it. Android does not let it mark texts as read on the phone.
6. The phone's calls show on every device, where you can answer (the call is answered on the phone), decline, silence, hang up and dial. Hold, swap and keypad tones are not possible for an app that is not the phone's dialler. Taking the call's sound on a Windows PC goes through Bluetooth hands-free (`phoneline/`); it needs a one-time Windows package registration and is not in the 0.6.0 installer yet. Windows lets only one app take a phone's calls, so this and Phone Link's calling exclude each other. An Android tablet cannot carry a phone's call sound at all.

On Linux, the core and the desktop app are written to build there (KDE Plasma is the reference desktop), but neither has been built or run on Linux yet.

## How it works

- **Every device is a peer.** There is no main computer and no companion phone. Each device runs the same core and announces its capabilities, such as `clipboard`, `notifications` or `files`, each with a role: a phone is a *source* of notifications, a computer or tablet is a *sink*. A feature works between two devices when one offers a role and the other offers its counterpart, and you can switch any capability off for any device. A platform with tighter rules simply joins with fewer capabilities.
- **One core, written in Rust.** Identity, discovery, pairing, encryption, connections, and the rules of each feature (deduplication, history, transfers) live in one library. The desktop app embeds it directly; the Android app calls it through Kotlin bindings generated by [UniFFI](https://github.com/mozilla/uniffi-rs). Each app adds only the platform's own part: reading the clipboard, showing notifications, the interface.
- **Direct, encrypted connections, no account.** Networking is built on [iroh](https://github.com/n0-computer/iroh). Each device creates a key pair on first run, and its public key is its identity. Devices find each other on the local network with mDNS and connect over QUIC, authenticated by those keys. Between networks, iroh tries a direct connection over the internet and falls back to a relay that passes on encrypted traffic it cannot read; this path is built in but has not yet been tested away from home. There is no AxiHub server and nothing to sign in to.
- **Pairing you confirm on both devices.** Either both screens show the same six-digit code and you confirm it on each, or one device shows a pairing code as a QR code and as text, which the other scans or pastes; that code is valid for two minutes and works once.
- **Screens through scrcpy.** For Android screens the desktop app downloads a pinned scrcpy release, checks it against a fixed checksum, and runs it over adb, outside the AxiHub connection.

```mermaid
flowchart LR
    subgraph PC["Windows or Linux computer"]
        DA["Desktop app<br/>Tauri + React"] --- C1["AxiHub core<br/>Rust"]
    end
    subgraph Phone["Android phone"]
        AA["Android app<br/>Kotlin"] --- C2["AxiHub core<br/>Rust"]
    end
    subgraph Tablet["Android tablet"]
        AT["Android app<br/>Kotlin"] --- C3["AxiHub core<br/>Rust"]
    end
    C1 <-->|"paired, encrypted<br/>(iroh, QUIC)"| C2
    C1 <-->|"paired, encrypted"| C3
    C2 <-->|"paired, encrypted"| C3
    DA -.->|"scrcpy over adb<br/>(screen mirroring)"| Phone
```

### What is in this repository

| Folder | What it holds |
|---|---|
| [`core/`](core/README.md) | `axihub-core`, the shared Rust core used by every app |
| `cli/` | `axihub-cli`, a command-line client of the core: a reference for app shells, and a second device for testing |
| [`desktop/`](desktop/README.md) | The desktop app for Windows and Linux: a Tauri 2 shell in Rust with a React and TypeScript interface |
| [`android/`](android/README.md) | The Android app, in Kotlin with Jetpack Compose |
| [`devicetools/`](devicetools/README.md) | `axihub-devicetools`: downloads, checks and runs scrcpy and adb for the desktop app |
| [`phoneline/`](phoneline/README.md) | `axihub-phoneline`: a phone's call sound on Windows over Bluetooth hands-free |
| [`website/`](website/README.md) | The project website, a static site |
| `vendor/` | Patched copies of two local-discovery crates; each folder's `PATCH.md` says what changed and why |
| [`docs/`](docs/README.md) | Design documents, the protocol, and the contracts between the core and the apps |

## Getting AxiHub

Installers are on the [Releases page](https://github.com/omar0alaa/AxiHub/releases). Install AxiHub on at least two devices, for example a Windows PC and an Android phone.

### Windows

- Download the Windows installer from the latest release. It has been used on Windows 11 only.
- The installer is not code-signed yet, so Windows SmartScreen will warn that it does not recognise the app. Choose **More info**, then **Run anyway**. Only do this for an installer you downloaded from this repository.
- The first time AxiHub starts, Windows Firewall asks whether it may use the network. Allow it on private networks, or your other devices cannot find this one.
- The first time you close its window, AxiHub asks whether to keep running in the system tray (so your devices can still reach this PC) or to quit; you can change it in Settings.
- To show an Android screen, AxiHub downloads scrcpy and adb (about 11 MB) from the scrcpy project the first time you ask for it, and checks the download against a fixed checksum.

### Android

- Download the APK from the latest release and install it. Your browser or file manager will ask for permission to install apps from unknown sources, and Play Protect may warn about an app it does not know.
- It needs Android 10 or later on a 64-bit ARM device, which covers most phones and tablets from recent years. It does not need Google Play services, so it also runs on Huawei devices with HarmonyOS 4.x. HarmonyOS 5 and later cannot run Android apps.
- The APK is signed with a preview key, not a release key. If a later release is signed with a different key, Android will not install it over this one: you would have to uninstall, reinstall and pair again.
- **Allow AxiHub to run in the background.** Many Android brands freeze or stop background apps, and a frozen AxiHub cannot answer your other devices. The app's setup screen walks you through notification permission, battery optimisation and your brand's own settings. On ColorOS (OPPO, OnePlus, realme), allow auto launch, allow background activity and lock AxiHub in recent apps. On HarmonyOS, set AxiHub to manage its app launch manually. For other brands, [Don't kill my app!](https://dontkillmyapp.com) explains the settings.
- To send your notifications to other devices, AxiHub needs notification access. On Android 13 and later, Android first blocks this for apps installed outside an app store: open AxiHub's App info, choose **⋮ > Allow restricted settings**, then grant notification access. The app leads you through it.
- Texts, calls, files and the screen without developer options are each off until you switch them on in the phone's Settings; each asks for its permissions at that moment and says why. On Android 15 and later the SMS permission is also a restricted setting for apps from outside a store, and the accessibility service for screen control is one from Android 13.

### Linux

There is no Linux package yet. You can build from source, but nothing has been tested on Linux so far.

## First steps

1. Put both devices on the same network. AxiHub is designed to connect paired devices away from home as well, through iroh's relays, but so far it has been used on a home network only.
2. On the phone, open AxiHub and finish the setup screen.
3. Pair them. On the computer, open **Add device**. Either pick the phone under the devices you can pair with, check that both screens show the same six-digit code, and confirm on both; or, on the phone, open **Add device > Scan a QR code** and scan the code the computer shows. Each device then appears in the other's list of devices.
4. Try a few things:
   - Copy text on the computer and paste it on the phone.
   - Drop a file onto the phone's page on the computer, or share a file to AxiHub on the phone.
   - Send a link, and ring the phone from the computer.
   - On the phone, give AxiHub notification access under **This device**. New notifications then appear on the computer, where you can reply to or dismiss them, and the phone's **Notifications** tab on the computer keeps the history, readable even while the phone is away.
   - Open the phone's **Screen** tab on the computer to download the screen tools and mirror it. Turn on wireless debugging (or connect a cable) first; the tab tells you what is missing.

If other devices stop finding the phone, the Android app can restart discovery from **Settings > If devices cannot find this one**. Both apps can export their activity log for a bug report. Logs contain device names, device IDs and local IP addresses, so look through them before posting them publicly.

## Building from source

Each component has its own README with full instructions. In short:

| Component | You need | Build and test |
|---|---|---|
| Core and CLI (root workspace) | Rust (stable; some dependencies need 1.95 or later) and a C compiler | `cargo build`, then `cargo test --workspace` |
| [Desktop app](desktop/README.md) | The above, plus Node 24 and pnpm 12. On Windows, the Visual Studio C++ build tools and WebView2 (part of Windows 11); on Linux, Tauri's WebKitGTK packages | In `desktop/`: `pnpm install`, then `pnpm tauri dev` to run it, `pnpm check` to test the interface, and `cargo test` in `src-tauri/` for the shell |
| [Android app](android/README.md) | Rust with the `aarch64-linux-android` target, cargo-ndk 4, JDK 17, and the Android SDK with platform 36 and NDK 28.2 | `powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -Test` builds the core, its Kotlin bindings and the APK, and runs the unit tests |
| [Device tools](devicetools/README.md) | Rust | In `devicetools/`: `cargo test` |

To work on the desktop interface without the network or any device, run `pnpm dev:mock` in `desktop/`. It opens the interface in a browser with simulated devices, clearly marked as mock data.

## Privacy and security

**What stays on your devices.** Everything AxiHub syncs (clipboard content, notifications and their history, text messages, call history, what is playing, files and links, screens) goes from one of your devices to another and nowhere else, except that it may pass, encrypted, through a relay (see below). There is no AxiHub server, no account and no telemetry. Each device keeps its own copy of the notification, text-message and call history and of its activity log; the titles, texts, numbers and names in them are encrypted on disk with a key derived from the device's secret key. Another device can browse only the folders a device chose to share, and only read and copy from them.

**What is encrypted on the way.** All traffic between your devices travels over QUIC connections, which are always encrypted (TLS 1.3), and both ends prove their identity with their keys. This includes traffic that passes through a relay. A device you have not paired can do only one thing: ask to pair. A device considers such requests only while pairing is open on it, limits how often each one may ask, and never accepts one without your confirmation.

**What others can see.**

- *Your local network:* so that your devices can find each other, each one announces its name, type, public key and local addresses on the network. Anyone on the same network can see those.
- *Relays:* when two devices cannot reach each other directly, their encrypted traffic passes through public relay servers run by n0, the company behind iroh. A relay can see the two devices' public keys, their IP addresses, and when and how much they send. It cannot read the content.
- *Address lookup:* to be reachable away from home, each device publishes a record on n0's public lookup service that links its public key to its relay. Its name is never published.
- *Local network only*, in Settings, turns relays and internet lookups off. Devices then connect only on the local network.
- *Screen tools:* scrcpy and adb are downloaded from the scrcpy project's GitHub releases, only when you ask for them.

**What is not protected yet.**

- Nothing has had an independent security review, and the protocol is not frozen.
- The device's secret key is protected by DPAPI on Windows and by the Android Keystore on Android. On Linux it is still a plain file, so on Linux anyone who can read AxiHub's data folder can also read the notification history.
- Notification icons, which apps sent notifications and when, and the last few clipboard images and long texts of the current session are stored unencrypted.
- Pairing means trust. By default, a paired device can put content on your clipboard and send you files without asking. You can change both in Settings, and switch any capability off for any device.
- Content that the source app marks as sensitive, such as a password manager entry, is not synced. Other content is, so a password copied from an app that does not mark it will reach your other devices.
- Wireless debugging and USB debugging, which screen mirroring needs, give a computer you have authorised full control of the device. Authorise only computers you trust.
- The Windows installer is not code-signed and the APK is signed with a preview key.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Roadmap

Pairing, device status, everyday sync, Android screens inside the app, and (in the 0.6.0 preview) texts, calls, media, storage and a screen route without developer options are built. Next:

- Test 0.6.0 on real phones and tablets, fix what that finds, and ship call sound through the PC in the installer.
- Check everyday sync end to end between Android and Windows, and use it daily until it holds up for a week without manual fixes.
- Build and test the desktop app on Linux, with KDE Plasma first.
- Contact names and a contact list for texts and calls.
- Later: using a phone as a touchpad, one keyboard and mouse across computers, controlling a computer remotely, a tablet as a second screen, and clients for macOS and iOS.

The full plan, with exit criteria for each phase, is in [docs/06-roadmap.md](docs/06-roadmap.md).

## Contributing

Bug reports, testing on devices I do not own, and code are all welcome. Reports from Android brands other than OnePlus and Huawei are especially useful, because background limits differ from brand to brand. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test each part, the conventions the code follows, and where help is most useful.

## Licence

AxiHub is released under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for attribution, and [THIRD-PARTY.md](THIRD-PARTY.md) for the third-party software and assets it includes or downloads, with their licences. The fonts bundled with the apps are under the SIL Open Font License 1.1.

## Acknowledgements

AxiHub stands on a lot of other people's work. In particular:

- [scrcpy](https://github.com/Genymobile/scrcpy), by Romain Vimont and Genymobile, which shows and controls Android screens.
- [iroh](https://github.com/n0-computer/iroh), by n0, which handles keys, connections and relays, and its [mDNS address lookup](https://github.com/n0-computer/iroh-address-lookups) built on Roland Kuhn's [swarm-discovery](https://github.com/rkuhn/swarm-discovery).
- [Tauri](https://tauri.app), the desktop app's shell, and [React](https://react.dev), its interface.
- [UniFFI](https://github.com/mozilla/uniffi-rs), by Mozilla, which connects the Rust core to Kotlin.
- [Jetpack Compose and AndroidX](https://developer.android.com/jetpack), including CameraX, [ZXing](https://github.com/zxing/zxing) for QR codes, and [JNA](https://github.com/java-native-access/jna).
- [SQLite](https://sqlite.org) through [rusqlite](https://github.com/rusqlite/rusqlite), [Tokio](https://tokio.rs), [rustls](https://github.com/rustls/rustls), [RustCrypto](https://github.com/RustCrypto) and [BLAKE3](https://github.com/BLAKE3-team/BLAKE3).
- [Lucide](https://lucide.dev) icons, the [Bricolage Grotesque](https://github.com/ateliertriay/bricolage) typeface, and [three.js](https://threejs.org) for the website's 3D desk.

[KDE Connect](https://kdeconnect.kde.org), [Sefirah](https://github.com/shrimqy/Sefirah), [MyPhone](https://github.com/BestOwl/MyPhone) and [LocalSend](https://localsend.org) showed what is possible and how others solved the same problems. AxiHub uses them as references only; none of their code is copied.

---

AxiHub is an [openbit.space](https://openbit.space) project.
