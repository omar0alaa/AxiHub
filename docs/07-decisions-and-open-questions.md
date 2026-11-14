# 07 Decisions and open questions

## Decision log

Status: **Accepted** means settled. **Proposed** means it is the working assumption until a spike or a preference changes it.

| # | Decision | Status | Reason | Revisit if |
|---|---|---|---|---|
| D1 | Peer mesh with capabilities, not a phone-to-PC companion model | Accepted | The goal is a hub of equal devices that later platforms can join with fewer capabilities | — |
| D2 | Platforms now: Android, Windows, Linux. macOS and iOS later | Accepted | These are the devices I own | — |
| D3 | Personal use first; ADB, Shizuku and sideloading are acceptable | Accepted. The project was made public on 2026-11-14 under Apache-2.0; the sideloaded APK and the Windows installer are published with it | Removes the main Android limits at no cost to me | App stores are planned |
| D4 | Shared core in Rust | Accepted. On 2026-11-13 the core, inside the Android test app, discovered, paired with and pinged the PC from both the phone and the tablet. Overnight behaviour on battery is still to be measured | One protocol implementation for every platform, including future Apple and HarmonyOS ones | S2 shows Rust on Android is too painful |
| D5 | iroh for networking | Proposed; works between the PC, the phone and the tablet on the LAN (2026-11-13) after fixing which network adapter discovery uses. LAN without internet, remote use and the Linux machine are still untested | Stable 1.0, devices addressed by key, LAN and remote in one library, Kotlin and Swift bindings | S1 fails on local discovery or offline LAN use |
| D6 | Tauri 2 desktop app for Windows and Linux | Proposed | One codebase for both, reusable for macOS | Tray, autostart or MSIX packaging prove unreliable |
| D7 | React + TypeScript for the desktop UI | Proposed | Common default; no strong reason | I prefer another framework |
| D8 | Native Kotlin Android app with the Rust core embedded | Proposed; the core loads and runs on the phone and the tablet (2026-11-13). On the phone the app has to be kept out of ColorOS's background freeze by settings, and the overnight test on battery is still to be run | The Android side is mostly system services that must be native | S2 fails, or the freeze cannot be prevented |
| D9 | Bundle scrcpy for Android screen control | Accepted | Proven, Apache-2.0, far better than anything worth writing myself | — |
| D10 | JSON control messages, raw streams for bulk data | Proposed | Easy to inspect while the design moves | Before freezing the protocol for release |
| D11 | Calls use Bluetooth HFP with the computer as the hands-free device | Accepted | Android offers no other route to call audio | — |
| D12 | No code copied from GPL projects | Accepted | Kept the licence choice open; the project was then released under Apache-2.0 (2026-11-14), which GPL code could not be mixed into | — |
| D13 | Spikes before features | Accepted | Three core promises rest on unverified platform behaviour | — |
| D14 | The Android app uses no Google Play Services | Accepted | The Huawei tablet has none | — |
| D15 | The Huawei tablet is treated as an Android device, on HarmonyOS 4.x | Accepted; confirmed 2026-11-13: HarmonyOS 4.3 is Android 12 (API 31), the app runs and ADB works over USB. It has no wireless debugging | The tablet runs HarmonyOS 4.3, which runs Android apps and ADB | The tablet moves to HarmonyOS 5 or later |
| D16 | Each system on a dual-boot machine is its own hub device | Accepted | Separate keys and trust lists need no shared storage between systems | — |
| D18 | Windows app ships as a full MSIX package, not a sparse package | Accepted. Calls need package identity (observed). A sparse package also worked in the S5 test, so this is a preference, not a requirement | The apps that take calls successfully are full MSIX; the failing reports used sparse or no packaging (spike S5) | A full package proves awkward for the Tauri app |
| D17 | KDE Plasma is the reference Linux desktop | Accepted | It is what I use, and it supports clipboard access, tray and portals on Wayland | A public release needs GNOME support |
| D19 | The per-brand background settings (battery exemption, auto-launch) are a required part of the Android app's setup, not an optional tip | Accepted (2026-11-13) | ColorOS froze both test apps in the background despite a foreground service and the screen being on, until the settings were applied | A way is found to stay awake without them |
| D20 | On Android, an incoming pairing request raises a notification | Accepted (2026-11-13); in [08 App contract](08-app-contract.md) | The test app showed the prompt only inside its own window, so a pairing timed out with the phone on its home screen | — |
| D21 | Screen mirroring offers a visible switch between touch mode and mouse mode | Proposed (2026-11-13) | Touch mode cannot select text by dragging; mouse mode can but felt a little laggy on the tablet; I want both | — |

## Risks

| Risk | Likelihood | Impact | Response |
|---|---|---|---|
| Windows calls API refuses third-party apps | Retired: on 2026-11-13 the test app registered for the phone, saw a real call, and carried two-way audio on the PC | — | Answering and dialling from the PC are still to be tested |
| Only one app can hold a phone's call registration on Windows | Certain if two apps try. Observed between two test packages; Phone Link itself was not tested as the second app | Whichever registered first wins; the other is denied until it unregisters. Unregistering frees the phone at once, with no re-pairing | Remove the phone from Phone Link before using AxiHub for calls; the app unregisters cleanly when handing calls back and tells the user when access is denied |
| Linux hands-free calling is unreliable or undocumented | Medium | Calls missing on Linux | Spike S6; try oFono; otherwise defer |
| Wireless debugging keeps turning off | Certain (on every Wi-Fi drop) | Screen control and automatic clipboard break until it is switched back on | App re-enables it on Wi-Fi connect with a one-time ADB grant; manual toggle or USB as a last resort |
| ColorOS refuses the one-time settings grant | Occurred (2026-11-13): the grant fails with a missing `GRANT_RUNTIME_PERMISSIONS` error | The phone cannot restore wireless debugging by itself | Switch on "Disable permission monitoring" in Developer options and retry; not yet retried, and the test needs an app that declares the permission |
| The Huawei tablet has no wireless debugging | Confirmed (2026-11-13): the setting cannot be switched on | Mirroring and the shell worker on the tablet need a USB cable | The tablet is a USB device for those two; everything else runs over the LAN |
| Shizuku behaves differently on ColorOS or HarmonyOS 4.3 | Medium; Shizuku not yet tried on either device | Automatic clipboard missing on that device | The ADB-started worker already works on both devices; manual fallbacks exist |
| A system toast appears on every automatic clipboard read | Per sources, on Android 12 and later. Not seen on the phone (ColorOS 16); not yet checked on the tablet | Annoying; may make automatic sync unwanted | Turn off "Show clipboard access", or use the tile instead |
| The tablet gets upgraded to HarmonyOS 5 or later | Low while upgrades are declined | Android app cannot run on the tablet; screen control of it is lost | Decline that upgrade; a native HarmonyOS client is a separate project |
| ColorOS or HarmonyOS freezes or stops the app in the background | Observed on ColorOS (2026-11-13): it froze both test apps with a foreground service running and the screen on. Not observed on HarmonyOS | The device neither announces nor answers; clipboard copies arrive late (58.9 s once); the first failed pairing on the phone may have been this too, which is not confirmed | Per-brand battery and auto-launch settings, required in the app's setup (D19). With them the stall did not recur in short tests, so the overnight test on battery still decides. Detect and log gaps; reconnect on wake |
| The device sleeps with the screen off | Certain | The phone is unreachable from other devices until it wakes | Reconnect on wake; S2's overnight test measures the gaps; a wake lock is the costly alternative |
| A future Android release closes the shell-worker clipboard route | Medium | Clipboard from Android becomes manual | Manual tile and share entry always exist |
| Dual boot breaks the phone's Bluetooth pairing | Certain without action | Calls work in only one of the two systems | Copy the pairing key between systems; document the steps |
| Scope: the feature list is large for one person | High | Nothing reaches daily use | Phases 1 and 2 are the product; everything after is optional |
| Local discovery depends on a pre-1.0 companion crate | Medium; it already needed a patch (2026-11-13) | An update could break discovery, or drop the patch | Pin the version and keep the patched copy; a plain mDNS advertisement is a small replacement |
| Discovery uses the wrong network adapter on a desktop | Occurred (2026-11-13): on the PC the library picked a Hyper-V/WSL virtual adapter and never reached the LAN | Devices do not find each other, with no error | The S2 core joins and sends on the endpoint's own LAN addresses; the desktop app must do the same and filter virtual adapters out of what it advertises. The S1 binary still has the bug |
| A pairing request goes unseen on Android | Occurred (2026-11-13) | Pairing times out after 90 s | A notification for incoming requests (D20) |
| The PC's Bluetooth dongle drops connections | Unknown; the user reports the phone and a controller disconnecting now and then. Call audio worked in the test | Call audio could drop or sound poor | Check the dongle's power-saving setting; consider a better adapter; first suspect if calls misbehave |
| The phone cannot be debugged over USB on my PC | Occurred (2026-11-13): Windows loads a generic driver for the phone's debug interface | No USB fallback for the phone | Wireless debugging works; the driver problem has not been investigated |
| iroh's relays are run by a third party | Low | Remote connections depend on them (content stays encrypted) | "Local network only" setting; self-host a relay later |

## Answered questions

| Question | Answer (2026-11-13) |
|---|---|
| Linux desktop | KDE Plasma, Wayland and X11 sessions |
| Android devices | OnePlus Ace 3 (phone), Huawei MatePad 11.5 S 2026 (tablet) |
| Phone system version | ColorOS 16.0.5 (Android 16) |
| Tablet system version | HarmonyOS 4.3 |
| Separate machines or dual boot | Both: some separate machines and at least one dual-boot |
| Bluetooth and Wi-Fi on the computers | Yes, all |
| Does the Rust core run inside an Android app? (S2) | Yes, on both devices: the library loads and the hub starts on Android 16 and Android 12. Discovery, pairing and ping over the LAN pass with a build that fixes the discovery interface choice |
| Do wireless debugging and Shizuku work on HarmonyOS 4.3? (S3, S4) | Wireless debugging: no, it is not available on the tablet, and mirroring needs USB. Shizuku: still untested |
| How fast and reliable is the shell-worker clipboard read on each device? (S4) | Detection takes about 30 ms on the tablet and within milliseconds on the phone. On the phone, delivery to the app takes 4 to 9 ms with the app in the background once the battery and auto-launch settings are applied; before that, one copy was 58.9 s late. Long-run reliability and delivery on the tablet are still to be tested |
| Does `RegisterApp` work for a packaged third-party app on the current Windows 11 release? (S5) | Yes on build 26200, provided `RequestAccessAsync()` is called on the same object first. No signing, token or extra capability is needed, and a sparse package also works |
| Does call audio go through the PC? (S5) | Yes: the user confirmed two-way audio over the PC's Bluetooth dongle on a real call that was answered on the phone. Answering from the PC and dialling from the PC are untested |
| Does ColorOS block the shell worker's clipboard access, or show the toast? (S4) | No block, and no toast appeared on the phone (ColorOS 16). The tablet's toast is not yet reported |

## Open questions

### For me to answer

1. **Desktop UI framework:** is React fine, or is there a preference?
2. **Remote use:** should devices connect away from home through relays by default, or stay local-network only?
3. **Priority check:** is the phase order right, or is something in a late phase (for example calls) wanted sooner?

### For the spikes to answer

- Does iroh's local discovery work with no internet connection? (S1)
- How heavy is the Rust core on battery life, on each device? (S2)
- Does the background service survive overnight on ColorOS and on HarmonyOS? (S2; the freeze on ColorOS is known, and the overnight test on battery with the settings applied is the one that decides)
- Can the app restore wireless debugging by itself after a reboot, on the phone? (S3; not possible on the tablet, which has none. The ColorOS grant failed once and has not been retried with "Disable permission monitoring" on)
- Does Shizuku work on ColorOS and on HarmonyOS 4.3? (S4)
- Does the clipboard worker deliver to the app on the tablet, and does the toast appear there? (S4)
- Does the clipboard worker keep working after long idle and with the screen off? (S4)
- Can the PC answer a call, move its audio on command, and dial out? (S5)
- Does Phone Link give up the phone, or get refused, when AxiHub holds the registration? (S5; only two test packages were tried against each other)
- Does `org.pipewire.Telephony` expose answer, hang up and dial? (S6)
- Does the copied Bluetooth pairing key keep calls working in both systems of the dual-boot machine? (S5, S6)

### For later

- Binary schema or JSON for the frozen protocol.
- Sunshine and Moonlight integration, or an own desktop stream.
- ~~Licence for a public release.~~ Settled: the project was made public on 2026-11-14 under Apache-2.0.
- Whether a native HarmonyOS client is worth building.
