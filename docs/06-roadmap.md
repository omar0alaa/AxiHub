# 06 Roadmap

Phases are ordered by dependency and by daily usefulness. There are no calendar dates: each phase ends when its exit criteria are met.

## Phase 0: Spikes

Small throwaway experiments in `spikes/` (kept locally, not published). Each answers one question that the design depends on. Results are written back into [02 Feasibility](02-feasibility.md) and [07 Decisions](07-decisions-and-open-questions.md).

| # | Question | Method | Pass | If it fails |
|---|---|---|---|---|
| S1 | Can two devices find each other, pair and exchange an encrypted message with iroh? | Minimal Rust program on Windows and Linux: local discovery, connect by key, send one message each way. Then with one device off the LAN. | Works on LAN without internet, and remotely | Use plain QUIC with mDNS on the LAN and add remote access later |
| S2 | Does the Rust core run inside an Android app? | Build S1 as a native library, call it from Kotlin through UniFFI, keep it alive in a foreground service overnight. | Android pairs with a desktop and stays connected with the screen off | Use iroh's Kotlin bindings directly and re-implement the thin protocol layer in Kotlin |
| S3 | Can the hub launch scrcpy smoothly on Windows and Linux? | Bundle scrcpy and ADB, connect over wireless debugging, open the mirror from a button. Test re-enabling wireless debugging after a reboot. | One click opens a controllable window; wireless debugging can be restored without touching the phone's settings | Accept a manual toggle after each reboot, or require USB once per boot |
| S4 | Can the Android app read the clipboard in the background? | Shell worker through Shizuku and through ADB; measure delay and battery use; test on each Android device. | A copy on the phone is detected within a second, with the screen on and the app in the background | Manual tile and share entry only |
| S5 | Can a third-party Windows app take phone calls? | MSIX-packaged test app using `PhoneLineTransportDevice`: request access, register, answer an incoming call, dial out. | Two-way audio on an answered call | Leave calls to Phone Link on Windows |
| S6 | Can a Linux app take phone calls? | Pair the phone, enable the hands-free role in PipeWire, drive `org.pipewire.Telephony` over D-Bus; try oFono if it falls short. | Two-way audio on an answered call | Drop calls on Linux, or revisit when the BlueZ telephony API matures |

**Devices:** S2, S3 and S4 run on both the OnePlus Ace 3 (ColorOS) and the Huawei MatePad (HarmonyOS 4.3). The two systems differ from stock Android in background limits and possibly in wireless debugging and Shizuku, so a pass on one says little about the other. S5 and S6 run on the dual-boot machine as well as a separate one, to cover the shared Bluetooth pairing.

**Tablet version:** confirmed as HarmonyOS 4.3 on 2026-11-13 (Android 12, API 31), so the Android app can run there.

**State after the first device session (2026-11-13).** The original questions above stand; this is how far each one got. The detailed write-ups (each spike's result file and the device session log) are not part of the public repository; what they found is stated here and in [02 Feasibility](02-feasibility.md), [04 Protocol](04-protocol.md) and [07 Decisions](07-decisions-and-open-questions.md).

- **S1: partial.** Passed between two instances on one PC, and the same core now connects the PC to the phone and the tablet over the LAN (through S2). That first S1 pass hid a bug: the discovery library picked a Hyper-V virtual adapter on the PC, and the S1 binary still has it. Still to test: a LAN with no internet, remote use, and the Linux machine.
- **S2: partial, mostly passing.** The Rust core loads and runs in the Android app on both devices. Discovery, pairing and ping over direct LAN paths pass on the tablet (code and token pairing) and on the phone (code pairing; the phone's token pairing was not completed). The phone's pings also passed in the background and with the screen off, while plugged in. Still to test: the overnight keep-alive on battery, on both devices, and the app's battery cost. ColorOS freezing the app in the background is a finding, not yet a verdict on D8: with the battery and auto-launch settings applied the freeze did not recur.
- **S3: partial.** The tablet mirrors and is controlled over USB, and has no wireless debugging. The phone pairs and mirrors over wireless debugging; USB debugging fails on my PC because of a generic Windows driver. ColorOS blocked the one-time settings grant, as predicted, and the retry with "Disable permission monitoring" on has not been done. The reboot tests have not been run, so "wireless debugging can be restored without touching the phone" is still unanswered. Linux is untested.
- **S4: partial, mostly passing.** The shell worker, started over ADB, detected copies within milliseconds on both devices, and on the phone delivered them to the app in the background once the battery settings were applied. Still to test: delivery to the app on the tablet, whether the toast appears on the tablet, long idle and screen off, battery use, and Shizuku on either device.
- **S5: partial, mostly passing.** Access, registration, connection and the phone line pass on build 26200, and a real call was seen with two-way audio through the PC, confirmed by the user. The earlier access-denied failure was a bug in the test app. Still to test: answering from the PC, moving audio on command, dialling out, and the dual-boot machine.
- **S6: not started.** It needs the Linux machine.

**Order:** S1, then S2 and S3, then S4. S5 and S6 can run at any point; they only affect phase 4.

**Exit:** every spike has a written result and the affected documents are updated.

## Phase 1: Foundation

The hub exists: devices pair and see each other.

**Status:** started. A core crate and a desktop app are being built, against the interface in [08 App contract](08-app-contract.md). The Android app and the rest of the exit criteria are still to come.

- Shared core: identity, trust store, connection manager, hello and capability exchange, `status` capability.
- Desktop app on Windows and Linux: tray icon, start at login, device list, pairing screens (QR display and confirmation code).
- Android app: foreground service, device list, pairing (QR scan and confirmation code), battery optimisation prompt.
- Per-device settings: rename, unpair, enable or disable each capability.
- Logging that can be exported, for debugging connection problems.

**Exit:** all my devices are paired with each other, reconnect on their own after sleep, reboot and network change, and show each other's status.

## Phase 2: Everyday sync

The features used many times a day.

- Clipboard sync, text then images.
- Notification mirroring with reply and dismiss, and a per-app filter.
- File and link sending: drag and drop, share menus, resume.
- Ring my device.

**Exit:** the first three success scenarios in [01 Vision and scope](01-vision-and-scope.md) work for a week without manual fixes.

## Phase 3: Screen and media

**Status (2026-11-28, core 0.6.0, not released):** built on Windows and Android against the interface in [10 Phase 3 contract](10-phase3-contract.md): media control, browsing a device's storage, and a second way to see a screen that needs no debugging option (the device captures its own screen after its consent prompt, and takes touches through its accessibility service; this also lets the tablet view the phone). All of it has run only against a simulated phone (`axihub-cli simulate phone`) and in unit tests. Nothing in this status has been tested on a real phone or tablet yet, and Linux is untested.

- Android screen view and control from Windows and Linux through scrcpy.
- Wireless debugging kept alive, as far as S3 allows.
- Media control across devices.
- Browse Android storage from the hub window.

**Exit:** one click on an Android device opens its screen, after a phone reboot as well.

## Phase 4: Communication

**Status (2026-11-28, core 0.6.0, not released):** built on Windows and Android: SMS conversations with history on every device and sending through the phone, call state and control (ring, answer, decline, dial, call history) on every device, and call audio on Windows through Bluetooth hands-free in a separate crate (`phoneline/`). Tested against a simulated phone and, for call audio, a scripted fake only: the Windows phone line needs a one-time package registration and the real phone, which has not been done with this code. What Android does not let a sideloaded, non-default app do (hold, swap, keypad tones, marking texts read) is refused in words. Contact photos and a contact list are not built. Linux calls (S6) are not started.

- SMS conversations and sending from the computer.
- Calls on Windows and Linux, depending on S5 and S6.
- Contact names and photos on call and message notifications.

**Exit:** a full day of messages and calls handled from the computer without picking up the phone.

## Phase 5: Computers as targets

- Phone or tablet as touchpad and keyboard.
- Remote commands.
- Shared mouse and keyboard between the two computers, then toward Android.
- Remote view and control of a computer (Sunshine and Moonlight evaluation first).

**Exit:** each computer can be controlled from every other device.

## Phase 6: Extras

In whatever order proves most wanted:

- Tablet as second screen.
- Phone as webcam.
- Hotspot on demand.
- Android controlling Android.
- Items from "Ideas not yet placed" in [05 Features](05-features.md).

## Phase 7: Opening up (only if I decide to release)

- Freeze the protocol as `axihub/1`; decide on JSON or a binary schema.
- Security review of pairing and the trust model.
- Remove or make optional every ADB and Shizuku dependency.
- Licence: chosen. The project was made public on 2026-11-14 under Apache-2.0 (`LICENSE`, `NOTICE`, `THIRD-PARTY.md`). Auditing bundled components is still open.
- macOS client (desktop app port), then an iOS client with its reduced capability set.
- Installers, updates, Android developer verification, store listings.

## What to do next

1. Done: the project was made public on 2026-11-14 under Apache-2.0, with the first release (0.4.0). Settle the folder layout from [03 Architecture](03-architecture.md) as the core and desktop app grow.
2. Test the 0.6.0 build on the real phone and tablet (it has only met a simulated phone): texts, calls and call audio, media, storage, and the screen without debugging, on ColorOS and HarmonyOS. Fix what that finds, then release it.
3. Finish the open spike tests that change design choices: the overnight keep-alive on battery (S2), the reboot and ColorOS grant tests (S3), clipboard delivery on the tablet and Shizuku (S4), and answering and dialling from the PC (S5).
4. Run S6 on the Linux machine, and the S1 tests on a LAN without internet and remotely.
5. Answer the remaining open questions in [07 Decisions and open questions](07-decisions-and-open-questions.md).
