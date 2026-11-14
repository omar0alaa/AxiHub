# Third-party software and assets

AxiHub's own code is under the [Apache License 2.0](LICENSE). This file lists the third-party work it contains, compiles in or downloads, grouped by where each piece ends up, with its licence.

Each licence below was read from the package's own metadata or licence file (Cargo manifests through `cargo metadata`, npm `package.json` and `LICENSE` files, Maven POMs and JAR manifests, and the files themselves) on 2026-11-14, for the versions in the lockfiles at that time. Exact versions are in `Cargo.lock`, `desktop/src-tauri/Cargo.lock`, `devicetools/Cargo.lock`, `desktop/pnpm-lock.yaml` and `android/app/build.gradle.kts`.

## In this repository

| Path | What it is | Licence |
|---|---|---|
| `vendor/iroh-mdns-address-lookup/` | Modified copy of [iroh-mdns-address-lookup](https://github.com/n0-computer/iroh-address-lookups) 0.6.1, by the n0 team. Changes are marked `AxiHub patch` and described in `PATCH.md` | MIT OR Apache-2.0 (declared in its `Cargo.toml`; the published crate ships no licence file, so `LICENSE-MIT` and `LICENSE-APACHE` from the upstream repository are included in the folder) |
| `vendor/swarm-discovery/` | Modified copy of [swarm-discovery](https://github.com/rkuhn/swarm-discovery) 0.6.6, by Roland Kuhn. Changes are marked `AxiHub patch` and described in `PATCH.md` | Apache-2.0 (`LICENSE.Apache_2.0` in the folder) |
| `android/app/src/main/res/font/` | [Hanken Grotesk](https://github.com/marcologous/hanken-grotesk), Copyright 2021 The Hanken Grotesk Project Authors; [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono), Copyright 2020 The JetBrains Mono Project Authors. Variable fonts | SIL Open Font License 1.1 (texts in `android/app/src/main/assets/licenses/`) |
| `android/app/src/main/kotlin/dev/axihub/ui/theme/Icons.kt`, `android/app/src/main/res/drawable/ic_tile_clipboard.xml` | Icon outlines drawn from [Lucide](https://lucide.dev); some Lucide icons derive from Feather | ISC (Lucide) and MIT (Feather); texts [below](#lucide-and-feather) |
| `android/app/src/main/aidl/android/content/IOnPrimaryClipChangedListener.aidl` | A two-line interface from the Android Open Source Project, copied so the clipboard helper compiles | Apache-2.0 |
| `android/gradlew`, `android/gradlew.bat`, `android/gradle/wrapper/` | The Gradle wrapper, Copyright 2015 the original authors | Apache-2.0 |

## Downloaded at run time

| What | When and from where | Licence |
|---|---|---|
| scrcpy 5.0.1 release archive (`scrcpy-win64-v5.0.1.zip`; on Linux `scrcpy-linux-x86_64-v5.0.1.tar.gz`, not yet tried) | Downloaded by the desktop app (through `devicetools/`) the first time the user asks to show an Android screen, from `https://github.com/Genymobile/scrcpy/releases`, and rejected unless it matches a SHA-256 written in `devicetools/src/bundle.rs` | scrcpy itself: Apache-2.0, Copyright (C) 2018 Genymobile, Copyright (C) 2018-2026 Romain Vimont (the archive's `LICENSE.txt`) |
| What the scrcpy archive also contains | On Windows: `adb.exe`, `AdbWinApi.dll` and `AdbWinUsbApi.dll` from Google's Android SDK Platform-Tools; the FFmpeg libraries (`avcodec`, `avformat`, `avutil`, `swresample`); SDL3; libusb | Each under its own licence, as distributed by the scrcpy project. AxiHub does not redistribute any of them |
| Microsoft Edge WebView2 runtime | Tauri's Windows installers download Microsoft's WebView2 bootstrapper during installation only if the runtime is missing. Windows 11 includes it | Microsoft's terms |

The archive's contents above were listed from a copy the desktop app installed on Windows. The Linux archive has not been unpacked or run.

## Compiled into the apps

### Rust crates

The core is compiled into the desktop app, the command-line client and the Android app's native library (`libaxihub_core.so`); the desktop app also compiles in `devicetools/` and the Tauri shell. Across the three lockfiles there are about 740 distinct crate versions, counting every platform and every build-time dependency. Each is under a permissive licence (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0, Unlicense, BSL-1.0 or CDLA-Permissive-2.0, alone or as alternatives) or under MPL-2.0. None is under the GPL; LGPL appears only as one option among MIT and Apache-2.0 (`r-efi`).

The main ones:

| Crates | Used for | Licence |
|---|---|---|
| `iroh`, `iroh-base`, `iroh-relay`, `iroh-dns` (n0) | Keys, connections, relays, address lookup | MIT OR Apache-2.0. `iroh` also contains parts derived from Tailscale, under BSD-3-Clause (its `LICENSE-BSD3`) |
| `quinn` | QUIC | MIT OR Apache-2.0 |
| `rustls` | TLS | Apache-2.0 OR ISC OR MIT |
| `ring` | Cryptographic primitives under rustls | Apache-2.0 AND ISC |
| `ed25519-dalek`, `curve25519-dalek` | Device keys | BSD-3-Clause |
| `aes-gcm`, `hmac`, `sha2` (RustCrypto) | History encryption, pairing proofs, hashes | MIT OR Apache-2.0 |
| `blake3` | Key derivation | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception |
| `rusqlite`, `libsqlite3-sys` | Notification history store | MIT |
| SQLite 3.53.2 (bundled source in `libsqlite3-sys`) | The database itself | Public domain ("The author disclaims copyright to this source code") |
| `webpki-roots` | Mozilla's root certificates, for relays and the scrcpy download | CDLA-Permissive-2.0 |
| `uniffi` (Mozilla) | Bridge between the Rust core and Kotlin | MPL-2.0 |
| `tokio`, `tracing` | Async runtime, logging | MIT |
| `serde`, `serde_json`, `thiserror`, `anyhow`, `rand`, `libc` | General purpose | MIT OR Apache-2.0 |
| `netdev`, `data-encoding` | Network interfaces, base32 | MIT |
| `swarm-discovery`, `hickory-proto`, `acto` | mDNS discovery | Apache-2.0; MIT OR Apache-2.0; Apache-2.0 OR MIT |
| `tauri`, `tauri-build`, `wry`, `tauri-plugin-autostart`, `-dialog`, `-opener`, `-single-instance`, `-window-state` | Desktop shell | Apache-2.0 OR MIT |
| `tao` | Desktop windowing (through Tauri) | Apache-2.0 |
| `windows`, `windows-sys` (Microsoft) | Windows APIs | MIT OR Apache-2.0 |
| `webview2-com` | WebView2 bindings (through Tauri) | MIT |
| `gethostname` | Computer name | Apache-2.0 |
| `png` | Clipboard images | MIT OR Apache-2.0 |
| `reqwest`, `tar`, `flate2` | Downloading and unpacking scrcpy | MIT OR Apache-2.0 |
| `zip` | Unpacking scrcpy on Windows | MIT |
| `clap` | Command line of `axihub-dt` (not in the desktop app) | MIT OR Apache-2.0 |

The MPL-2.0 crates, used unmodified: `uniffi` and its sub-crates (the runtime part is linked into the core; the binding generator runs only at build time), `attohttpc` (through iroh's port mapping), `option-ext` (through Tauri's autostart plugin), and `cssparser`, `cssparser-macros`, `dtoa-short` and `selectors` (HTML handling in Tauri and wry). Their source is available from crates.io.

### Desktop interface (npm packages bundled by Vite)

| Package | Licence |
|---|---|
| `react`, `react-dom`, `scheduler` | MIT |
| `@tauri-apps/api` | Apache-2.0 OR MIT |
| `qrcode`, and through it `dijkstrajs`, `pngjs`, `yargs` and their dependencies | MIT, some ISC |
| `lucide-react` (icons) | ISC; icons derived from Feather are MIT ([texts below](#lucide-and-feather)) |
| `@fontsource-variable/hanken-grotesk` (Hanken Grotesk, Copyright 2021 The Hanken Grotesk Project Authors) | SIL Open Font License 1.1 |
| `@fontsource-variable/jetbrains-mono` (JetBrains Mono, Copyright 2020 The JetBrains Mono Project Authors) | SIL Open Font License 1.1 |

`pnpm licenses list --prod` in `desktop/` gives the complete list (OFL-1.1, Apache-2.0 OR MIT, MIT and ISC only).

### Android libraries

| Library | Licence |
|---|---|
| Jetpack Compose (UI, Foundation, Material 3), AndroidX Activity, Core, Lifecycle | Apache-2.0 |
| CameraX (`camera-camera2`, `camera-lifecycle`, `camera-view`) | Apache-2.0 |
| Kotlin standard library, kotlinx.coroutines | Apache-2.0 |
| [ZXing](https://github.com/zxing/zxing) core 3.5.3 (QR codes) | Apache-2.0 |
| [JNA](https://github.com/java-native-access/jna) 5.19.1, including `libjnidispatch.so` (used by the UniFFI bindings) | Apache-2.0 OR LGPL-2.1-or-later; AxiHub uses it under Apache-2.0 |

The app uses no Google Play services or Firebase.

## Original to AxiHub

- The AxiHub icon (`desktop/app-icon.svg`, the icons generated from it in `desktop/src-tauri/icons/`, and the Android launcher and status-bar drawables) is original.
- The ring sound (`desktop/src-tauri/sounds/ring.wav`) is synthesised by AxiHub's own code (`desktop/src-tauri/src/platform/ring/synth.rs`) with no samples. It is under AxiHub's licence and may also be used under CC0 1.0.

## Used only to build and test

Not shipped in any app, each under its own licence: Vite, TypeScript, ESLint, Vitest, the Tauri CLI, Gradle and the Android Gradle Plugin, the Kotlin compiler, cargo-ndk, UniFFI's binding generator (built from `android/tools/uniffi-bindgen/`), JUnit and Robolectric.

## Keeping this file accurate

Update this file when a dependency is added, removed or changes licence. To check:

- Rust: `cargo metadata --format-version 1` in the root, `desktop/src-tauri/` and `devicetools/`, and read each package's `license` field.
- npm: `pnpm licenses list --prod` in `desktop/`.
- Android: the `<licenses>` element of each library's POM.

Release builds should also ship the full licence texts of what they compile in, generated from the lockfiles (for example with `cargo-about` for the Rust crates). That is not set up yet.

## Licence texts

The Apache License 2.0 is in [LICENSE](LICENSE). The SIL Open Font License 1.1, with each font's copyright line, is in [`android/app/src/main/assets/licenses/`](android/app/src/main/assets/licenses/).

### Lucide and Feather

```text
ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

Lucide's icons derived from the Feather project are under this licence:

```text
The MIT License (MIT)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
