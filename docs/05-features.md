# 05 Features

Each feature lists what it does, how each platform implements it, and which roadmap phase delivers it. Ratings are explained in [02 Feasibility](02-feasibility.md).

## Overview

| Feature | Comparable to | Phase | Rating |
|---|---|---|---|
| Device list and status | — | 1 | Proven |
| Shared clipboard | Universal Clipboard | 2 | Proven, with one direction Likely (Android to others: observed working, with conditions) |
| Notification mirroring | Phone Link notifications | 2 | Proven |
| File and link sending | AirDrop, Huawei Share | 2 | Proven |
| Ring my device | Find My | 2 | Proven |
| Android screen view and control | iPhone Mirroring, Multi-Screen | 3 | Proven |
| Media control | — | 3 | Likely |
| Browse device storage | — | 3 | Likely |
| SMS on the computer | Messages relay | 4 | Proven |
| Calls on the computer | iPhone calls on Mac | 4 | Likely on Windows (two-way audio observed), Risky on Linux |
| Device as touchpad and keyboard | — | 5 | Likely |
| Control a computer remotely | — | 5 | Likely |
| Shared mouse and keyboard | Universal Control | 5 | Likely |
| Remote commands | — | 5 | Likely |
| Tablet as second screen | Sidecar | 6 | Likely |
| Phone as webcam | Continuity Camera | 6 | Risky |
| Hotspot on demand | Instant Hotspot | 6 | Likely |
| Android controlling Android | — | 6 | Risky |

## Phase 1

### Device list and status

Every device shows the others: name, type, online or offline, battery level, charging state, connection type (local or relayed).

**How I picture the app (noted 2026-11-13):** the main window has a tab per device I own. Each tab shows that device and everything I can do with it, and I can connect to any device directly at any time. The UI should be good from the start, not a utility panel polished later. Devices, not features, are the top level of navigation.

- **Android:** battery and network state from system broadcasts.
- **Windows and Linux:** battery from the OS power APIs (UPower on Linux); desktops without a battery report none.

## Phase 2

### Shared clipboard

Copy on one device, paste on any other. Text first, then images.

| Platform | Read changes | Write |
|---|---|---|
| Android | Shell worker via Shizuku or ADB; fallback: quick-settings tile, share entry | Foreground service |
| Windows | Clipboard change listener | Standard clipboard API |
| Linux X11 | Selection owner events | Standard |
| Linux Wayland (KDE, wlroots) — my setup | `ext-data-control-v1` | `ext-data-control-v1` |
| Linux Wayland (GNOME) | Hotkey to send, no automatic read | Works while the app window is focused; otherwise through a helper window |

- Password-manager entries and other content flagged sensitive are skipped.
- A per-device switch turns sync off.
- The sources say that on Android 12 and later each automatic read shows a system toast ("Shell pasted from your clipboard") unless the "Show clipboard access" privacy setting is turned off. No toast appeared on the phone (ColorOS 16) on 2026-11-13; the tablet has not been checked. Setup should still offer the choice if the toast shows up.
- On the Huawei tablet there is no wireless debugging, so automatic reads need a USB connection after each reboot (confirmed). Without it, the tablet uses the tile. The worker itself detected copies within about 30 ms there; delivery to the app is untested.
- On the phone, copies reached the app in the background within a few milliseconds once the battery and auto-launch settings were applied. Before that, ColorOS froze the app and one copy arrived 58.9 s late, so those settings are a requirement for this feature.
- Tested so far with the worker started over ADB. Shizuku, long idle, screen off and battery use are not yet tested.

### Notification sync and history

A notification that arrives on one device shows up on my other devices, with reply and dismiss, and stays in a history I can open later from any of them. The case I asked for on 2026-11-13: a text or notification arrives on the phone and I read it on the tablet.

- **Every device can receive, not only computers.** The tablet is a sink for the phone's notifications just as the PC is.
- **Android (source):** notification listener service. Per-app filter so noisy apps can be muted.
- **Android (sink):** a normal Android notification for each synced one, grouped by source device, with reply where the original offered it.
- **Windows (sink):** toast notifications with inline reply.
- **Linux (sink):** `org.freedesktop.Notifications`, with actions; inline reply where the desktop supports it.
- Dismissal syncs both ways.
- **History:** each device tab has a notification history, searchable and grouped by app, kept for a configurable period (30 days by default).
- **Where the history lives:** each device keeps its own copy and fills in what it missed when it reconnects. That way the tablet can show the phone's history while the phone is off or away. The alternative, asking the phone every time, needs the phone to be reachable. Each copy is stored encrypted on the device, and a per-app switch keeps sensitive apps out of the history.
- Desktop as a source (computer notifications on the phone) is deferred until there is a reason for it.

### File and link sending

- Drag a file onto a device in the hub window, or use the OS share menu or the Android share sheet.
- Received files land in a configurable folder (`Downloads/AxiHub` by default) with a notification that opens them.
- Links open in the default browser on arrival, or wait in a notification, per setting.
- Folders are sent as a set of files that preserves structure.

### Ring my device

Plays a loud sound at full volume on the target, ignoring silent mode, until dismissed.

## Phase 3

### Android screen view and control

Click an Android device in the hub and its screen opens in a window, with keyboard, mouse and audio.

**What I found when I tried the first build (2026-11-14), and what has to change:**

- **The screen belongs inside the app.** The first build opens scrcpy's own window. I expected a live preview and control of the device inside its tab, with the separate window as an option. The plan is to receive the device's video stream in the app itself and draw it in the device's tab, instead of launching scrcpy's viewer.
- **The mirror window showed scrcpy's icon, not AxiHub's.** Any window AxiHub opens must carry its own icon and name.
- **It should not need USB or wireless debugging for everyday use.** Today the only route is adb, which means developer options on the device. I want it to work for an ordinary user. This is hard and comes later: the route without adb is for the AxiHub app on the device to capture its own screen and inject input through an accessibility service, which gives lower quality and asks for consent each session.

- **Windows and Linux (viewer):** bundled scrcpy and ADB, launched by the hub.
- **Android (source):** nothing to install beyond wireless debugging being on. The app reports the ADB address and keeps wireless debugging enabled where possible. Observed on the phone (wireless debugging, no errors) and on the tablet (USB only, because it has no wireless debugging). On my PC the phone cannot be used over USB, because Windows loads a generic driver for its debug interface.
- **Touch and mouse modes, with a visible switch.** In touch mode the mouse acts as a finger, which is smooth but makes click-and-drag text selection awkward. In mouse mode the device sees a real mouse and keyboard, so selection works as on a computer, but it felt slightly laggy on the tablet. Tested on both devices on 2026-11-13; I want to switch between them while mirroring.
- Extras that scrcpy provides and the hub can expose: screen off while mirroring, launching a single app in its own virtual display, recording, copy and paste, drag a file onto the window to push it to the device.

### Media control

See what is playing on any device and control it: play, pause, next, previous, seek, volume.

- **Android:** media sessions through the notification listener.
- **Windows:** System Media Transport Controls session manager.
- **Linux:** MPRIS over D-Bus.

### Browse device storage

Open an Android device's storage from the computer's file manager.

- **Android:** file server inside the app, using all-files access.
- **Windows and Linux:** start with a browser panel inside the hub window; a mounted drive is a later improvement.

## Phase 4

### SMS on my other devices

Read conversations and send messages from the computer or the tablet, with the full message history available on each.

- **Android (source, the phone):** SMS and contacts permissions. MMS and RCS are out of scope at first; RCS has no public API.
- **Desktop and tablet (sinks):** a conversation view in that device's tab, and replies from notifications.
- **History:** conversations are synced the same way as the notification history, so they can be read on the tablet or the computer while the phone is unreachable. Sending still needs the phone to be reachable, because only it has the phone line.

### Calls on the computer

The phone rings; answer on the computer and talk through its microphone and speakers. Dial from the computer.

| Platform | Call audio and control | Status |
|---|---|---|
| Windows | `PhoneLineTransportDevice` API over Bluetooth HFP, full MSIX package | Likely: Sefirah ships it, and my own test registered, saw a real call and carried two-way audio through the PC; answering and dialling from the PC are untested |
| Linux | PipeWire as hands-free unit, `org.pipewire.Telephony`; oFono as alternative | Risky |
| Android tablet | Not available | Blocked |

- The hub connection supplies contact names, photos and call history, which Bluetooth alone does not carry well.
- Works only within Bluetooth range of the phone.
- On the dual-boot machine, the Bluetooth pairing key must be copied between Windows and Linux so the phone stays paired with both.
- Only one app can take a given phone's calls on Windows. Observed between two test packages; the Phone Link case is inferred. Using AxiHub for calls means taking the phone out of Phone Link's calling.
- The app needs its own incoming-call window with answer and decline, and a control to move the call's audio between the PC and the phone. The test app had none.
- Call audio runs through the PC's Bluetooth adapter, a Bluetooth 4.0 USB dongle that the user says drops connections now and then. It worked in the test; it is the first suspect if call audio drops.
- If the Windows spike fails, Phone Link stays in charge of calls on Windows and the hub shows call notifications only.

## Phase 5

### Device as touchpad and keyboard

Use a phone or tablet as a wireless touchpad and keyboard for a computer.

- **Android (source):** a touch surface and the on-screen keyboard.
- **Windows (sink):** `SendInput`.
- **Linux (sink):** `uinput` on X11 and wlroots; the RemoteDesktop portal on GNOME and KDE Wayland.

### Control a computer remotely

See and control a computer's screen from a phone, tablet or another computer.

- First option to evaluate: integrate Sunshine and Moonlight, which already do low-latency desktop streaming.
- Second option: own stream. Capture (Windows Graphics Capture; PipeWire via the ScreenCast portal), hardware H.264 encoding, video on a hub data stream, decoded natively on the viewer.

### Shared mouse and keyboard

Move the pointer off the edge of one computer's screen and continue on another device.

- **Desktop to desktop:** input events over the hub connection; arrangement of screens set in the hub window.
- **Desktop to Android:** scrcpy's HID keyboard and mouse mode, without showing the mirror window.

### Remote commands

Lock, sleep, shut down, or run a user-defined command on a computer from another device. Each command is defined on the target, never sent as free text.

## Phase 6

### Tablet as second screen

A tablet extends a computer's desktop.

- **Windows:** needs a virtual display driver.
- **Linux:** a virtual output on wlroots and KDE; harder on GNOME.
- Reuses the video stream from phase 5.

### Phone as webcam

The phone's camera and microphone appear as a webcam on the computer.

- scrcpy can already stream the camera. The hard part is presenting it as a camera device: a virtual camera on Windows, `v4l2loopback` on Linux.

### Hotspot on demand

A computer with no network asks the phone to turn on its hotspot, then joins it.

- **Android:** hotspot toggle through Shizuku. Triggered over Bluetooth, since there is no network yet.

### Android controlling Android

Control the phone from the tablet.

- Option A: the tablet app acts as an ADB client and scrcpy viewer.
- Option B: screen capture plus accessibility gestures, with a consent prompt each session.

## Ideas not yet placed

- Do-not-disturb sync across devices.
- Recent photos from the phone, shown on the computer.
- Continue browsing: open the current tab on another device.
- Unlock a computer when the phone is nearby and unlocked.
- Shared audio: play one device's sound through another's speakers.
