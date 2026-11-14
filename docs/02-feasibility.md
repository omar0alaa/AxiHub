# 02 Feasibility

Research as of November 2026, updated with the first tests on real devices on 2026-11-13. Claims with a source link were checked against that source. Claims marked "observed" were seen on my own devices that day. Claims without either come from general platform knowledge and are confirmed or corrected by the spikes in [06 Roadmap](06-roadmap.md).

## Rating key

| Rating | Meaning |
|---|---|
| Proven | An existing project already does this the same way |
| Likely | Public APIs exist; no known blocker |
| Risky | Possible on paper, but with reported failures or thin documentation |
| Blocked | The platform does not allow it |

## Summary

| Feature | Android | Windows | Linux |
|---|---|---|---|
| Clipboard: receive | Proven | Proven | Proven |
| Clipboard: send automatically | Likely (shell worker observed on both devices; needs USB on the tablet and the per-brand battery settings on the phone) | Proven | Proven on X11, KDE, wlroots; Blocked on GNOME Wayland |
| Notifications: source | Proven | Likely | Likely |
| Notifications: display | Proven | Proven | Proven |
| File transfer | Proven | Proven | Proven |
| Screen: be viewed and controlled | Proven (scrcpy; observed on both devices, the tablet over USB only) | Likely | Likely (portal permission prompt on Wayland) |
| Screen: view and control another device | Risky (Android as scrcpy client) | Proven | Proven |
| Calls: take the phone's call | Blocked (tablet) | Likely (observed: registration, a real call and two-way audio through the PC; answering and dialling from the PC untested) | Risky |
| SMS: source | Proven | n/a | n/a |
| Media control | Proven | Likely | Likely |

## Findings by area

### Viewing and controlling an Android device

- scrcpy is the standard tool. It mirrors and controls Android over ADB with no app installed on the phone. Version 5.0 (October 2026) added GPU hardware decoding; 4.0 added resizable virtual displays; audio forwarding has existed since 2.0 and needs Android 11 or later. [Ubuntu Handbook](https://ubuntuhandbook.org/index.php/2026/10/scrcpy-5-0-hardware-decoding/), [AlternativeTo](https://alternativeto.net/news/2026/5/scrcpy-4-0-brings-sdl3-support-dynamic-aspect-ratio-enhanced-camera-controls-and-more/)
- scrcpy is Apache-2.0 licensed, so it can be bundled. Sefirah does exactly this. [IT-Connect](https://www.it-connect.tech/sefirah-the-open-source-app-that-links-android-to-windows-and-linux-pcs/)
- It needs ADB: USB debugging, or wireless debugging on the same network.
- The current scrcpy release is 5.0.1. Its Windows and Linux x86_64 archives both include adb, so nothing else needs bundling. There is no official Linux ARM build. (Spike S3)
- Wireless debugging turns itself off whenever Wi-Fi disconnects or the access point changes, according to the Android source. In practice that means after every reboot, although that chain is inferred and not yet observed on my devices. One article also reports an inactivity timeout; S3 found no source for it and it stays unconfirmed. (Spike S3, [Android Authority](https://www.androidauthority.com/android-wireless-adb-auto-reconnect-3624945))
- Shizuku has the same limit and must be restarted after each reboot. [Shizuku guide](https://shizuku.rikka.app/guide/setup/)
- Community tools restore it by granting the app the `WRITE_SECURE_SETTINGS` permission once over ADB, after which the app switches wireless debugging back on by itself. The sources say the grant survives reboots; these are small community projects, so it is tested in S3. [Shizuku discussion](https://www.github.com/RikkaApps/Shizuku/discussions/462)
- ColorOS reportedly refuses that grant until "Disable permission monitoring" is switched on in Developer options. HarmonyOS 4.x tablets may have no wireless debugging page at all; sources conflict. Sources: a [droidwin.com guide](https://droidwin.com/exception-occurred-while-executing-grant-put-fixed/) (OnePlus, Realme and Oppo: the option name and a restart), the [Detour pull request 254](https://github.com/rwadada/Detour/pull/254) (the newer name, untested on a device), and [Shizuku issue 2149](https://github.com/RikkaApps/Shizuku/issues/2149) (one report that the option appears after switching the system language to English). For HarmonyOS, Chinese-language community articles disagree on whether a "Wireless debugging" page exists; the pages themselves could not be read, so this is unconfirmed until tested.
- A fixed port (`adb tcpip 5555`) does not survive a reboot either and is not a more reliable route.
- The alternative without ADB is screen capture plus an accessibility service that injects gestures. It works from any device, but quality is lower and Android asks for capture consent every session.

Observed on my devices on 2026-11-13 (spike S3):

- **Tablet (HarmonyOS 4.3, Android 12): no wireless debugging.** The setting cannot be switched on, and `settings put global adb_wifi_enabled 1` from the shell leaves the value at 0. Mirroring, and any shell worker, need a USB cable. Mirroring over USB works at 1792x1168: scrcpy logs one encoding error at start and then recovers, and typing and pasting from the PC and copying from the tablet to the PC all worked.
- **Phone (ColorOS 16.0.5, Android 16): wireless debugging works.** Pairing with a code worked, adb then reconnected by itself through mDNS, and the mirror opened with no errors.
- **Phone, USB debugging does not work on this PC.** Windows loads a generic "WinUsb Device" driver for the phone's debug interface and adb cannot see it. Wireless debugging was used instead.
- **ColorOS blocks the one-time settings grant, as predicted.** `pm grant ... WRITE_SECURE_SETTINGS` from the shell fails with a missing `GRANT_RUNTIME_PERMISSIONS` error. It has not yet been retried with "Disable permission monitoring" switched on. A real grant test also needs an app that declares the permission, which neither test app does.
- On the phone the shell can write `adb_wifi_enabled` (the command returned without error while it was already 1), and the allowed connection time is seven days.
- **Input modes:** by default the mouse acts as a finger, so click-and-drag does not select text. With the HID keyboard and mouse options it behaves like a real mouse but felt a little laggy on the tablet.
- The reboot tests, which decide whether wireless debugging can be restored without touching the phone, have not been run.

**Decision:** use scrcpy from Windows and Linux. Treat "wireless debugging stays on" as something a spike must solve; on the tablet it cannot be solved, so the tablet is a USB device for mirroring.

### Clipboard

- Since Android 10, only the focused app and the default keyboard can read the clipboard. A background service cannot. [KDE bug 428167](https://bugs.kde.org/show_bug.cgi?id=428167)
- KDE Connect therefore sends the phone's clipboard only when the user taps a button or tile. [KDE forum](https://discuss.kde.org/t/clipsync-only-work-one-way-not-both/50350)
- Sefirah gets automatic sync by running a small worker with shell privileges through Shizuku or desktop ADB, with an accessibility service as fallback. [Sefirah-Android v3.1.0](https://newreleases.io/project/github/shrimqy/Sefirah-Android/release/v3.1.0)
- Writing to the Android clipboard from a foreground service is allowed, so sync toward Android is unaffected.
- Windows has no restriction.
- Linux depends on the desktop. X11 has no restriction. On Wayland, background clipboard access needs the `ext-data-control-v1` protocol, which KDE Plasma, Sway, Hyprland, Niri and other wlroots compositors support. GNOME does not support it and has shown no intent to. [wayland.app](https://wayland.app/protocols/ext-data-control-v1), [Mutter issue 524](https://gitlab.gnome.org/GNOME/mutter/-/issues/524)

Findings from spike S4 research (sources: Android's own `ClipboardService.java`, `IClipboard.aidl`, `ClipDescription.java` and the Shell package manifest at [android.googlesource.com](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-16.0.0_r1) for tags android-10.0.0_r1 to android-17.0.0_r1; scrcpy's [ClipboardManager wrapper at v3.2](https://github.com/Genymobile/scrcpy/blob/v3.2/server/src/main/java/com/genymobile/scrcpy/wrappers/ClipboardManager.java); and the Sefirah project's issues [47](https://github.com/shrimqy/Sefirah-Android/issues/47), [23](https://github.com/shrimqy/Sefirah-Android/issues/23) and [85](https://github.com/shrimqy/Sefirah-Android/issues/85); the S4 write-up itself is not part of the public repository):

- The shell worker should work on Android 10 through 17: the system gives the shell user background clipboard access and lets it register a change listener.
- **Each read shows a toast, according to the sources.** On Android 12 and later, every copy the worker picks up is reported to show "Shell pasted from your clipboard". The only way to remove it is the system-wide "Show clipboard access" privacy switch. The device test below did not see it on the phone.
- The accessibility fallback is a guess-and-grab heuristic with no real clipboard exemption. Sefirah's maintainer calls it inaccurate, and it conflicts with banking apps. It stays optional and off by default.
- KDE Connect's log-reading trick needs a consent tap after every app start on Android 13 and later, and is reported failing on 15 and 16. Not used.

Observed on my devices on 2026-11-13 (spike S4 test app, worker started over ADB; Shizuku not tried):

- **Detection works on both devices.** On the tablet (Android 12) the worker, running as the shell user, registered its listener with no errors and detected three copies about 30 ms after each one, including one made while the test app was not on screen, which the app's own listener did not see. On the phone (Android 16) it detected every copy.
- **Delivery to the app on the phone works.** With the worker switched on, the app connected to it over local TCP, received the four copies buffered earlier, and then received live copies 6 to 9 ms after each one while on screen.
- **Delivery to the app on the tablet is untested.** The app was not connected to the worker, so the copies were buffered, and the worker's attempt to wake the app failed because the test app's service is not exported. That is a test-app bug, not a platform limit.
- **No toast on ColorOS 16.** The user saw no "Shell pasted from your clipboard" message on any copy, although the worker read the text and "Show clipboard access" was left at its default. Whether the toast appears on the tablet has not been reported. So ColorOS's own clipboard controls did not block the shell user either.
- **ColorOS froze the app in the background until the battery settings were applied.** One copy made in WhatsApp while the test app was in the background reached the app 58.9 s late, while the worker had detected it on time, and the app logged "no reply to pings for 40 s" at the same moment. The freeze is the inference; it was not inspected on this app (it was on the S2 app, see the OnePlus section). After the battery-optimisation exemption and auto-launch settings were applied, two copies made in the background arrived 6 ms and 4 ms after each copy and the stall did not recur. That was a short test: long idle and screen off are not yet tested.
- HarmonyOS 4.3 does correspond to Android 12 (API 31): the S2 test app's setup screen on the tablet shows it.
- HarmonyOS 4.3 has no wireless debugging (see above), so the worker on the tablet needs a USB connection after every reboot.

**Decision:** one shell worker with two ways to start it: Shizuku when it is running, otherwise the desktop over ADB. The quick-settings tile and share-sheet entry are always present as the manual fallback. On GNOME Wayland, fall back to a hotkey that sends the clipboard. The ADB route is the one tested so far.

### Calls on the computer

Android does not let apps capture or inject call audio. The only route is Bluetooth Hands-Free Profile (HFP), with the computer acting as the headset.

**Windows**

- The `PhoneLineTransportDevice` API in `Windows.ApplicationModel.Calls` exposes paired phones for HFP calling. The open-source MyPhone project used it to dial and answer. [Microsoft Learn](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.calls.phonelinetransportdevice), [MyPhone](https://github.com/BestOwl/MyPhone)
- Developers report `RequestAccessAsync()` returning `DeniedBySystem` on Windows 11 for apps without package identity. One report says the same call returns `Allowed` once the app is packaged. [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/1663702/deniedbysystem-returned-when-i-was-used-phonelinet), [Microsoft Q&A, build 26300](https://learn.microsoft.com/en-us/answers/questions/6041632/phonelinetransportdevice-registerapp-has-no-effect)
- The same build 26300 report says `RegisterApp()` then has no effect, which would still block calls. It is one report on an Insider build. On build 26200 `RegisterApp()` did take effect (see below); the spike's inference is that the report may have hit the same per-object access rule, which is not confirmed.
- The app needs the `phoneLineTransportManagement` capability, and the PC's Bluetooth adapter must support hands-free.
- **Update from spike S5:** a third party now ships this. Sefirah 3.0.0 (July 2026) added Bluetooth calling on Windows: receiving and dialling calls, and routing audio between PC and phone. [Sefirah v3.0.0](https://newreleases.io/project/github/shrimqy/Sefirah/release/v3.0.0) According to the spike's research, it is a full MSIX package using these same APIs, and Windows' own Bluetooth stack carries the audio, so the app only controls the call.
- Only one app can hold a phone's hands-free registration. The research says a phone already registered by Phone Link gives `DeniedBySystem` until it is removed and paired again. Observed: while one test package held the registration, a second package got `DeniedBySystem`, and unregistering the first freed the phone at once with no re-pairing. Phone Link was not holding the phone that day and was not tested as the second app, so the Phone Link case is still inferred. Either way AxiHub calls and Phone Link calls are mutually exclusive per phone.
- The failing reports used a sparse package or no package. The working apps are full MSIX, which is what AxiHub will use. In the test here a sparse package also worked, so the packaging form is not what decides it; package identity is.
- On my PC (build 26200) the prerequisites are in place: the hands-free role is enabled, the phone-calls privacy setting allows access, and the Rust `windows` crate covers every class needed.

Observed on my PC on 2026-11-13 (spike S5, with Developer Mode on and the phone paired in Windows Bluetooth settings):

- Without package identity `RequestAccessAsync()` returns `DeniedBySystem`; with identity it returns `Allowed`.
- **The earlier `E_ACCESSDENIED` from `RegisterApp()` and `ConnectAsync()` was a bug in the test app.** Windows records the access result per `PhoneLineTransportDevice` object, and the test app used a fresh object for each step. Calling `RequestAccessAsync()` on the same object before registering and connecting fixes it. The order is: get the device, request access, register if not registered, connect, all on one object.
- After the fix the app registered (`IsRegistered` true), connected, and one Bluetooth phone line appeared for the phone with `CanDial` true. The registration persists across processes until the app unregisters.
- Not needed: code signing, the `phoneCallSystem` capability, a Limited Access Feature token, a window or UI thread, or pairing from inside the app. The Developer Mode registration only needed the package publisher changed from the "unsigned package" form to a plain name.
- **A real call was seen.** Windows itself launched the test app through its phone-call activation when a call was in progress. The app saw the call in the Talking state with the caller's number, and Windows moved the call's audio to the PC.
- **Two-way audio was confirmed by the user:** they heard the caller through the PC and the caller heard them through the PC's microphone, over the CSR8510 Bluetooth dongle. The call was answered on the phone, through the mirror window, and its audio was switched to the PC from the phone's own call screen. Answering from the PC, moving audio on command and dialling from the PC are untested.
- The test app is a console tool, so nothing appeared on the PC for the call. The real app needs its own incoming-call window with answer and decline.

**Linux**

- PipeWire can act as the hands-free device with the phone as the audio gateway, and exposes call control over D-Bus as `org.pipewire.Telephony`. [PipeWire telephony README](https://codetest.hyprland.org/fdo-mirrors/pipewire/src/commit/5aa46bbdddaffa185ffdc9f6dba564de2af0baa2/spa/plugins/bluez5/README-Telephony.md)
- oFono is the older alternative and has a documented end-to-end setup on a Raspberry Pi. [Sipfront](https://sipfront.com/blog/2025/03/automating-calls-on-real-mobile-devices-with-bluetooth-hfp-on-a-raspberry-pi/)
- Documentation is thin. The search did not confirm the full method list of the PipeWire service.

**Android tablet**

- The hands-free client role exists in Android but is not available to third-party apps on stock devices. A tablet cannot take the phone's calls.

**Decision:** calls remain the least certain feature, with Linux now the larger unknown. Windows has passed registration, a real call and two-way audio; finish answering and dialling from the PC, and spike Linux (S6, not started) before promising it. If Windows fails on those, the fallback is to leave calls to Phone Link.

### Notifications and SMS

- Android's notification listener service gives a sideloaded app every notification, including reply actions. KDE Connect and Sefirah both rely on it.
- On Android 13 and later, a sideloaded app must be granted "Allow restricted settings" before notification or accessibility access can be enabled. It is a one-time manual step.
- SMS read and send use standard permissions. Google Play restricts them, which does not affect a sideloaded app.
- Windows toasts and the Linux `org.freedesktop.Notifications` D-Bus service display notifications. Reading other apps' notifications on a desktop (desktop as a source) uses the Windows notification listener API or a D-Bus monitor on Linux.

### File transfer

- No platform restriction. LocalSend, KDE Connect and Sefirah all do it over the local network.
- Browsing the whole of Android storage from a computer needs the "all files access" permission, which is fine for a sideloaded app.

### Controlling a computer from another device

- Windows: screen capture through the Windows Graphics Capture or Desktop Duplication APIs, input through `SendInput`.
- Linux on X11: unrestricted capture and input.
- Linux on Wayland: capture and input go through the desktop portal (ScreenCast and RemoteDesktop), which shows a permission prompt.
- Sunshine and Moonlight already solve low-latency desktop streaming and are worth evaluating before writing a custom stream. Sunshine is GPL-3.0.

### Installing the Android app

- Google's developer verification started in four countries on 30 September 2026 and expands globally in 2027. ADB installs keep working, and a free limited-distribution account covers up to 20 devices for hobbyists. [Android Authority](https://www.androidauthority.com/android-sideloading-changes-timeline-3679204/), [Android Developers Blog](https://developer.android.com/blog/posts/android-developer-verification-rolling-out-to-all-developers-on-play-console-and-android-developer-console)

Not a blocker for personal use.

### Networking

- iroh reached 1.0 in June 2026 with a stable wire protocol. It dials devices by public key over direct QUIC connections, with hole punching and encrypted relays as fallback, and ships Kotlin and Swift bindings. [iroh 1.0](https://iroh.computer/blog/v1), [AlternativeTo](https://alternativeto.net/news/2026/6/iroh-1-0-launches-with-stable-key-based-addressing-and-broad-language-support/)
- Local-network discovery works, through a separate companion crate that is still pre-1.0 (`iroh-mdns-address-lookup`). In spike S1, two instances on one PC found each other in about a second and connected directly with relays disabled. That test was misleading: both instances sat on the same wrong network adapter (see below).
- **Observed on 2026-11-13 (spike S2): discovery failed at first between the PC and the phone.** The discovery library joins the multicast group and sends without choosing a network interface. On this PC Windows chose a Hyper-V/WSL virtual adapter, so the PC never reached the real LAN. The S2 core fixes it by joining and sending on the endpoint's own LAN addresses, through a patched copy of the crate. Any desktop build must do the same, and should also filter virtual adapters out of what it advertises.
- **With that fix the Rust core, running in the Android test app, discovered, paired and pinged the PC, from both the tablet and the phone, over direct LAN paths** (pairing by code and by token on the tablet, by code on the phone; a few milliseconds to about 12 ms; one slower run on the tablet was Wi-Fi jitter, by inference). Android's own service discovery bridge also works on HarmonyOS. On the phone, pings kept passing with the app in the background for 30 s and with the screen off for 75 s, but the phone was plugged in, so the overnight test on battery is still needed.
- Still open: the nearby list flaps when several nodes are on the LAN, one IPv6 path keeps opening and closing, and the first pairing attempt on the phone (the token flow) failed for a reason that was not reproduced; the likely causes are the app freeze described below and a pairing prompt that nobody saw. A LAN without internet and remote use are not yet tested.

## Findings for my devices

### Huawei MatePad 11.5 S (2026)

- Reviews of the 2026 model list HarmonyOS 4.3, which is built on open-source Android and runs Android apps without conversion. It has no Google Play and no Google services. [Parkablogs](https://www.parkablogs.com/content/huawei-matepad-11-5-s-2026-review), [Expert Reviews](https://www.expertreviews.co.uk/technology/tablets-ereaders/huawei-matepad-11-5-s-2026-review), [Trusted Reviews](https://www.trustedreviews.com/reviews/huawei-matepad-11-5s-2026)
- On HarmonyOS 4.x the Android components are present and ADB works. [XDA](https://xdaforums.com/t/harmonyos-next-hdc-issue-solved.4704329/)
- HarmonyOS 5 and later (HarmonyOS NEXT) removed Android compatibility: no APKs, `hdc` instead of ADB, and standard scrcpy does not work. A community port of the scrcpy server exists but cannot stream or inject input yet. [Wikipedia](https://en.wikipedia.org/wiki/HarmonyOS_5), [scrcpy-harmonyos-server](https://github.com/jiawei89/scrcpy-harmonyos-server)
- My tablet shows HarmonyOS 4.3 (confirmed 2026-11-13), which is Android 12 (API 31), so the Android app runs on it. The model is SLG-W09.
- Observed 2026-11-13: wireless debugging is not available (the setting cannot be switched on), so mirroring and the shell worker need USB. Mirroring over USB works. The shell worker detects copies within about 30 ms. Shizuku has not been tried. The Rust core runs in the test app and pairs and pings over the LAN.
- Huawei's power management stops background apps unless the app is set to "manage manually" in app launch settings. No freeze was observed on the tablet in these tests.

**Consequences:**

- The Android app must not depend on Google Play Services (no Firebase messaging, no Play-delivered QR scanner, no Play integrity checks).
- If the tablet runs or is upgraded to HarmonyOS 5 or later, the Android app stops working there. A native HarmonyOS client would be a separate app. The shared Rust core should carry over, since Rust has an OpenHarmony target and bindings for HarmonyOS's app language. [ohos_napi_rs](https://gitcode.com/openharmony-tpc/ohos_napi_rs/blob/master/README.md) Screen control of the tablet would be lost.

### OnePlus Ace 3

- A China-market phone running ColorOS 16.0.5 (confirmed on the device, 2026-11-13), which is based on Android 16. [The Tech Outlook](https://www.thetechoutlook.com/news/os/coloros-june-2026-update-now-rolling-out-in-china-with-lock-screen-island-kugou-music-support-oppo-bubble-trendy-selfie-screen-and-more/)
- Android 16 is recent enough for everything planned: wireless debugging and scrcpy audio need Android 11, and the background clipboard block and the "restricted settings" step for sideloaded apps both apply.
- It is not on the published ColorOS 17 (Android 17) lists found so far, so its Android version may stay where it is. [Android Authority](https://www.androidauthority.com/oneplus-color-os-17-eligible-devices-3689604/)
- ColorOS stops background apps aggressively. The app needs auto-launch allowed, battery use set to unrestricted, and to be locked in the recent-apps view.
- **Observed 2026-11-13: ColorOS freezes apps in the background even with a foreground service running and the screen on**, unless the battery and auto-launch settings are applied. It happened to both test apps. For the S2 app the frozen state was read directly: the process was in the frozen cgroup, used no CPU, and its discovery socket had 230 KB queued with 488 dropped packets, so it neither announced nor answered. For the S4 app it is inferred from a copy that arrived 58.9 s late. After the battery-optimisation exemption and auto-launch settings were applied, the stall did not recur and the S2 app answered pings in the background and with the screen off (phone plugged in). Which of the settings matters most is not known, and long idle on battery is untested.
- Observed: wireless debugging pairing and mirroring work; USB debugging does not work on my PC because Windows loads a generic driver for the debug interface; the shell cannot grant `WRITE_SECURE_SETTINGS` (missing `GRANT_RUNTIME_PERMISSIONS`; not yet retried with "Disable permission monitoring" on); the shell worker detects every copy and delivers to the app in the background once the battery settings are applied; and no clipboard toast appeared. Shizuku has not been tried.
- The user reports that the phone's Bluetooth connection to the PC drops by itself; see the section on the PC's Bluetooth adapter.

### Linux with KDE Plasma

- KDE's compositor supports `ext-data-control-v1`, so background clipboard sync works on Wayland as well as X11. [KDE bug 513822](https://bugs.kde.org/show_bug.cgi?id=513822), [wayland.app](https://wayland.app/protocols/ext-data-control-v1)
- The system tray works natively.
- Input injection and screen capture on Wayland go through the desktop portal, which KDE implements.
- The GNOME limits described above do not affect my machines. They matter only for a public release.

### Windows PC Bluetooth adapter

- The PC's Bluetooth is a USB dongle that reports itself as "CSR8510 A10", Bluetooth 4.0, on Microsoft's generic driver. It shares a USB hub with another device, and Windows is allowed to power it down to save energy.
- The user reports that the phone disconnects by itself and that the DualSense controller sometimes does too. A phone showing "disconnected" right after pairing is normal on Windows when no app is using a Bluetooth profile, but that does not explain the controller drops, which point at the dongle or its power setting. The system log shows no Bluetooth errors for the previous 24 hours.
- Call audio worked through this dongle in the S5 test. If call audio later drops or sounds poor, it is the first suspect.

### Dual-boot machine

- Windows and Linux share one Bluetooth adapter and therefore one Bluetooth address. The phone keeps a single pairing key per address, so pairing in one system breaks the pairing in the other.
- The known fix is to pair in both systems and then copy the pairing key from one to the other so they match.
- This affects calls only (phase 4). Everything else runs over Wi-Fi.

## Existing projects

| Project | What it is | Use for AxiHub |
|---|---|---|
| [scrcpy](https://github.com/Genymobile/scrcpy) | Android mirroring and control over ADB, Apache-2.0 | Bundle it |
| [Sefirah](https://github.com/shrimqy/Sefirah) | Phone Link alternative for Windows and Linux with Android, GPL-3.0 | Reference for clipboard worker and notification handling; do not copy code |
| KDE Connect | Mature cross-platform device link, GPL | Reference for protocol and pairing design |
| [MyPhone](https://github.com/BestOwl/MyPhone) | Calls over Bluetooth on Windows | Reference for the calls API |
| LocalSend | Cross-platform file transfer | Reference for transfer UX |

None of them is a peer hub: they pair one phone with one computer. That is the gap AxiHub fills. Trying Sefirah for a few days is still worthwhile to learn what a good version of each feature feels like.

## Later platforms

- **macOS:** broadly as open as Windows and Linux. The Tauri desktop app carries over.
- **iOS:** no third-party screen control, no background clipboard, no file-system browsing. Realistic capabilities are notifications, calls over Bluetooth and file drop. The capability model exists so iOS can join with that smaller set.
