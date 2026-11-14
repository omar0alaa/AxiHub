# 01 Vision and scope

## The problem

Each vendor's continuity features stop at the edge of that vendor's product line. A Windows PC, a Linux machine and Android devices from different brands get none of it, or get a partial version tied to one brand (Phone Link works best with Samsung, for example).

## The goal

A hub where my devices behave like one system:

- Copy on one device, paste on another.
- See and answer the phone's notifications, messages and calls from the computer.
- View and control one device from another.
- Move files and links between devices with one action.
- Use one keyboard and mouse across devices.

## Principles

1. **Every device is a peer.** There is no "main" computer and no "companion" phone. Each device announces what it can do, and the others use it.
2. **Capabilities, not platforms.** Features are defined as capabilities a device may or may not offer. A platform with tighter restrictions joins with a smaller set instead of being excluded.
3. **The protocol is the product.** Pairing, encryption and message formats are written down before they are implemented, so a new platform means a new client, not a redesign.
4. **Local first, no account.** Devices talk directly to each other. There is no AxiHub server, no sign-in and no telemetry.
5. **Secure by default.** Only paired devices can talk, and everything on the wire is encrypted end to end.
6. **Reuse what is proven.** scrcpy for Android mirroring, iroh for networking. Original work goes into the hub experience, not into re-solving solved problems.

## My devices

| Device | System | Role in the hub |
|---|---|---|
| OnePlus Ace 3 | ColorOS 16.0.5, based on Android 16 | Phone; the only device with a phone line |
| Huawei MatePad 11.5 S (2026) | HarmonyOS 4.3 (confirmed on the device), Android-based, no Google services | Tablet |
| Computers | Windows 11 Pro, and Linux with KDE Plasma (Wayland and X11 sessions) | Some are separate machines, at least one dual-boots both systems. All have Bluetooth and Wi-Fi |

A dual-boot machine counts as two hub devices, one per system, that are never online at the same time.

## In scope now

- Platforms: Android (including Android-based HarmonyOS 4.x), Windows, Linux.
- One user (me), on my own devices.
- Sideloaded Android app. ADB and Shizuku are acceptable requirements.
- Features listed in [05 Features](05-features.md), built in the order given in [06 Roadmap](06-roadmap.md).

## Out of scope now

- macOS and iOS clients.
- App stores. (A public release of the source, with an installer and an APK for other people to sideload, was made on 2026-11-14 under Apache-2.0; see [07 Decisions](07-decisions-and-open-questions.md), D3.)
- Multiple users, sharing with other people's devices, guest access.
- Answering phone calls on an Android tablet (blocked by Android, see [02 Feasibility](02-feasibility.md)).
- A native HarmonyOS 5+ client. Needed only if the tablet moves off HarmonyOS 4.x.

## Keeping the future open

A later release with macOS and iOS should not require a rewrite. Three rules protect that:

- Nothing in the protocol assumes a specific operating system.
- Every feature that depends on ADB or Shizuku also has a manual fallback that works without them.
- No code is copied from GPL projects (such as Sefirah or KDE Connect) unless AxiHub is deliberately released under the GPL. Reading them for reference is fine.

## What success looks like

The first version is a success when these work daily without thought:

1. I copy text on the phone and paste it on either computer, and the reverse.
2. A phone notification appears on the computer I am using, and I can reply from there.
3. I drop a file on a device's icon and it arrives.
4. I click the phone in the hub and its screen opens in a window I can control.
5. The phone rings and I answer on the computer's headset.
