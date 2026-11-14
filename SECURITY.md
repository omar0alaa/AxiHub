# Security

## Reporting a vulnerability

Please report security problems privately, through GitHub's private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**, or go straight to <https://github.com/omar0alaa/AxiHub/security/advisories/new>. Do not open a public issue for a vulnerability.

A useful report says which component is affected (core, desktop app, Android app, device tools), which version or commit, how to reproduce the problem, and what an attacker would need: being on the same network, being a paired device, or having access to the device itself.

AxiHub is maintained by one person in their own time. Reports are read and answered as soon as possible, and fixes are released and credited (unless you prefer otherwise) once they are ready. Only the latest release and the `main` branch receive fixes.

## Current security posture

AxiHub is early software and has not had an independent security review. The network protocol is unstable (`axihub/0`). The [roadmap](docs/06-roadmap.md) plans to freeze it as `axihub/1` and to review pairing and the trust model before AxiHub is called stable.

What is in place:

- Each device has its own key pair, and its public key is its identity. All traffic between devices runs over QUIC connections (TLS 1.3, through iroh), authenticated by those keys on both ends, including traffic that passes through a relay.
- Pairing needs confirmation on both devices: either a six-digit code derived with a commit-and-reveal exchange, so a device in the middle cannot steer it, or a single-use pairing code that expires after two minutes. A device that is not paired can only ask to pair, only while pairing is open, and its requests are rate-limited.
- Every capability can be switched off per device, and the core enforces the switch on messages in both directions.
- The device's secret key is protected by DPAPI on Windows and wrapped by an Android Keystore key on Android. Notification titles, texts and action labels are encrypted on disk (AES-256-GCM, with a key derived from the device secret).
- Clipboard content that its source marks as sensitive is never sent.
- The scrcpy and adb download is rejected unless it matches a SHA-256 checksum built into the code.
- The Android clipboard helper listens on the loopback interface only and accepts only the AxiHub app, checked by its user ID and a token.

Known gaps:

- On Linux the device's secret key is stored in a plain file, so on Linux the at-rest encryption of the notification history does not protect against someone who can read AxiHub's data folder.
- Notification icons and metadata (which apps, when) and the last few clipboard images and long texts of a session are stored unencrypted.
- A paired device is trusted: by default it can put content on your clipboard and send files that are accepted without asking. Both are settings.
- Each device announces its name, type, public key and local addresses on the local network. When devices cannot connect directly, n0's public relays see the devices' public keys, IP addresses and traffic volume, though not its content. "Local network only" turns relays and internet lookups off.
- The Windows installer is not code-signed, the APK is signed with a preview key, and builds are not reproducible. scrcpy's PGP signature is not checked; the pinned checksum is the only integrity check.
- Screen mirroring relies on adb. A computer authorised for USB or wireless debugging has full control of the Android device, independently of AxiHub.
