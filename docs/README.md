# AxiHub design documents

One hub for all my devices, whatever ecosystem they come from.

Apple, Huawei and Samsung each offer a "continuity" experience (shared clipboard, calls on the computer, screen mirroring, file drop), but only between their own devices. AxiHub is the same idea without the lock-in: every device I own is an equal member of one hub.

These documents are the plan behind AxiHub. They were written before the code, in the first person, and are kept up to date as it is built. Findings are dated and marked as observed on a device or taken from a cited source. For what is built today, the component READMEs are the reference: [core](../core/README.md), [desktop](../desktop/README.md), [Android](../android/README.md) and [device tools](../devicetools/README.md).

## Documents

| Document | What it covers |
|---|---|
| [01 Vision and scope](01-vision-and-scope.md) | Why this exists, principles, what is in and out of scope |
| [02 Feasibility](02-feasibility.md) | Research findings per feature and platform, with sources and device results |
| [03 Architecture](03-architecture.md) | Peer model, components, technology stack, repository layout |
| [04 Protocol](04-protocol.md) | Identity, pairing, transport, messages and capabilities, including the phase 2 messages as built |
| [05 Features](05-features.md) | Feature catalog with the approach on each platform |
| [06 Roadmap](06-roadmap.md) | Spikes and build phases with exit criteria |
| [07 Decisions and open questions](07-decisions-and-open-questions.md) | Decision log, risks, and questions still to answer |
| [08 App contract](08-app-contract.md) | The interface between the shared core and the desktop and Android apps, for phase 1 |
| [09 Phase 2 contract](09-phase2-contract.md) | The same interface for clipboard, notification sync with history, files, links and ring |
| [10 Phase 3 contract](10-phase3-contract.md) | The same interface for text messages, calls, media, storage, the screen without developer options, and the gaps the desktop rebuild found (core 0.6.0) |
| [11 Device test plan](11-device-test-plan.md) | How 0.6.0, built against a simulated phone, meets the real phone and tablet |

01 to 07 are the design. 08 to 10 are contracts: the core implements them, the apps call them, and a change to one updates the contract, the core and both apps together. [CONTRIBUTING.md](../CONTRIBUTING.md#how-the-design-documents-are-used) explains how they are used.

Several documents refer to `spikes/`, the throwaway experiments of phase 0 (S1 to S6) and their `RESULT.md` files. The spikes are not part of the public repository; their results are summarised in [02 Feasibility](02-feasibility.md), [06 Roadmap](06-roadmap.md) and [07 Decisions](07-decisions-and-open-questions.md).

## Where things stand

As of 2026-11-14:

- **Phase 0, spikes.** S1 to S5 were run on real devices on 2026-11-13 and mostly pass; the tests still open are listed in [06 Roadmap](06-roadmap.md). The Linux spike (S6) has not been run.
- **Phase 1, foundation, and phase 2, everyday sync,** are built in the core, the desktop app and the Android app: pairing, device status, clipboard, notification sync with history, files, links and ring. On Windows they were checked end to end against the command-line client; between the Android app and another device, phase 2 had not yet been checked end to end.
- **Phase 3** has started with Android screens in the desktop app, through bundled scrcpy, in scrcpy's own window.
- Calls on Windows were proven in spike S5 but are not in the app. Linux code exists but has not been built or run on Linux. Nothing is built for macOS or iOS.

As of 2026-11-28 (the 0.6.0 preview): Android screens show inside the desktop app; phase 3 (media, storage, a screen route without developer options) and phase 4 (text messages, calls, call sound on Windows) are built in the core and both apps against [10 Phase 3 contract](10-phase3-contract.md), and tested against a simulated phone, not yet on real devices ([11 Device test plan](11-device-test-plan.md)). [06 Roadmap](06-roadmap.md) has the details.

The [root README](../README.md#status) has the per-platform table.

## Devices in scope now

- An Android phone: OnePlus Ace 3 (ColorOS 16.0.5, Android 16)
- An Android-based tablet: Huawei MatePad 11.5 S 2026 (HarmonyOS 4.3, no Google services)
- Computers running Windows 11 and Linux with KDE Plasma, some separate and at least one dual-boot, all with Bluetooth and Wi-Fi

**Possible later:** macOS and iOS.

## The plan in one page

- **Model:** every device is a peer that announces what it can do (its capabilities). Any device can use any capability another one offers.
- **Shared core:** one Rust library handles identity, discovery, pairing, encryption and transport on every platform.
- **Apps:** a Tauri desktop app for Windows and Linux, and a native Kotlin app for Android. Both embed the shared core.
- **Networking:** iroh (peer-to-peer QUIC, devices addressed by public key), which works on the LAN and is designed to work away from home.
- **Screen control of Android:** bundle scrcpy instead of writing a mirroring stack.
- **First step:** six short technical spikes that tested the risky parts before any feature work. Results are in [06 Roadmap](06-roadmap.md).

## What is hard

Most of the hub is well-trodden ground. These areas are not:

1. **Calls on the computer.** On Windows the API worked in the test on my PC: the app registered for the phone, saw a real call, and the user confirmed two-way audio through the PC. Answering and dialling from the PC are untested, and only one app can hold a phone's calls at a time, so Phone Link and AxiHub exclude each other. The Linux route is thinly documented and untested.
2. **Automatic clipboard from Android.** Android blocks background clipboard reads; the workaround is a shell worker started over ADB (Shizuku untested). It detected copies within milliseconds on both devices and reached the app on the phone, but it needs a USB cable on the tablet, and on the phone it works only with the battery and auto-launch settings applied.
3. **Keeping the Android app alive.** ColorOS freezes apps in the background even with a foreground service, unless per-brand battery and auto-launch settings are applied. The overnight test on battery is still to be run.
4. **Calls on an Android tablet.** Not possible on stock Android. This one is out of scope.
5. **The Huawei tablet.** The Android app runs on HarmonyOS 4.x only; HarmonyOS 5 and later cannot run Android apps at all. The tablet has no wireless debugging, so mirroring it needs USB.

Details are in [02 Feasibility](02-feasibility.md).
