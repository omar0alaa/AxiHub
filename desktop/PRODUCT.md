# Product

<!-- impeccable:product-schema 1 -->

> Scope: the AxiHub desktop app (Tauri, Windows and Linux). Written from the project's planning documents (`../docs/`) and the build brief, without a live interview. Facts marked *(inferred)* were not confirmed by the user directly.

## Platform

web

The UI is a web view inside a Tauri 2 desktop shell. It runs on Windows 11 and on Linux with KDE Plasma (Wayland and X11). It should feel at home on both without imitating either.

## Users

One person: the owner of the devices. They own a Windows 11 PC, Linux machines running KDE Plasma (one dual-boots), a OnePlus Ace 3 phone (ColorOS, Android 16) and a Huawei MatePad tablet (HarmonyOS 4.3). They open the hub window from the tray to check on a device or act on it, then go back to work. Most of the time the window is closed and the app runs in the tray.

## Product Purpose

A personal cross-device hub, like the continuity features Apple and Huawei ship for their own devices, but for a mixed set of devices where every device is an equal peer. Phase 1: devices pair, connect on their own, and show each other's status (online state, connection path, latency, battery). Later phases add clipboard, notifications, files, screen control, media, messages and calls.

Success for phase 1: all of the user's devices are paired, reconnect on their own after sleep, reboot and network change, and show each other's status.

## Positioning

Peer-to-peer, local first, no account and no server. Devices are addressed by public key and connect directly on the LAN or, when away, through an encrypted relay. Capabilities, not platforms: each device announces what it can do and can be switched off per device.

## Operating Context

- Lives in the system tray, starts at login when the user chooses, and keeps running when the window is closed.
- Devices, not features, are the top level of navigation: one tab per device, including this device. "Tabs with different devices I have that I can connect to directly anytime with good UI." *(user's words)*
- Pairing: confirmation code (six digits, both sides accept), or a QR code / text token shown on one device and scanned or pasted on the other. Offers expire after two minutes; unanswered sessions after 90 seconds.
- The window may be resized narrow and docked beside other work.

## Capabilities and Constraints

- Phase 1 capability: `status`. Phase 2 (`clipboard`, `notifications`, `files`, `link`, `ring`, docs/09-phase2-contract.md) is built in the desktop UI and appears only when this device's hub and the other device both offer it. Later areas (screen, calls and messages, media) must have an obvious place but must not appear as fake controls before they exist.
- Phase 3 (Android screen view and control) is built in the desktop shell, not the core: a Screen view on each Android device's page opens its screen in scrcpy's own window, with a visible switch between touch and mouse input. The user tried both: touch makes click-and-drag text selection awkward, mouse mode selects text but felt a little laggy on the tablet; they want the choice. The phone connects over wireless debugging only (on their PC Windows has no ADB driver for it over USB) and the tablet over a cable only (HarmonyOS has no wireless debugging).
- The user's own words for phase 2: "Notification sync and history, so if I get a text or notification on my phone I can view it on my tablet, same with SMS." Each device tab holds that device's notifications and their history, readable while the device is offline.
- The UI talks to the shared Rust core through the contract in `../docs/08-app-contract.md`. Until the core is wired in, a mock backend drives the UI and must be clearly labeled as mock wherever it is active.
- A dual-boot machine is two hub devices that are never online at the same time.

## Brand Commitments

- Name: AxiHub. No existing logo; a simple, original mark is acceptable. No other brand's marks.
- No emoji as icons; one icon set used consistently. *(brief)*
- UI quality is a requirement from the start. *(user)*

## Evidence on Hand

No real device data yet. Mock data is synthetic and labeled as such.

## Product Principles

1. Every device is a peer; this device is a tab like the others.
2. State is always visible and truthful: online, connecting, offline, direct or relayed.
3. Nothing pretends to exist: no controls for capabilities that are not built.
4. Pairing is a security act; the code and the decision are the focus of that screen.
5. Calm by default: the app is opened briefly and should read in a glance.

## Accessibility & Inclusion

Full keyboard navigation with visible focus; light and dark themes following the system; respects reduced motion. *(inferred: standard bar, no specific needs stated)*
