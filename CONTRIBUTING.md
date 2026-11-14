# Contributing to AxiHub

AxiHub is early and maintained by one person. Bug reports, testing on other devices, reviews and code are all welcome. This page explains how to build and test each part, how the design documents are used, and the conventions the code follows.

Please report security problems privately, as described in [SECURITY.md](SECURITY.md), not in a public issue.

## Where help is most useful now

1. **Testing on devices I do not own.** Android brands other than OnePlus and Huawei, and Windows 10. The most valuable report says whether the Android app keeps running in the background, which settings it needed, and whether pairing, the clipboard, notifications and files work with a computer.
2. **Linux.** The desktop app has not been built or run on Linux yet. Building it on KDE Plasma (Wayland and X11), and writing the Linux clipboard, notification and ring pieces that are placeholders today, would move it from "untested" to usable. So would a Secret Service or KWallet key store, since Linux currently keeps the device key in a plain file. Each placeholder module describes its plan.
3. **Review of pairing and encryption.** The design is in [docs/04-protocol.md](docs/04-protocol.md) and the behaviour in [core/README.md](core/README.md). Nothing has had an outside review.
4. **Upstreaming the discovery patches.** The `PATCH.md` files in `vendor/` say which changes could go to the upstream projects.

Please open an issue before starting anything larger than a fix, so we can agree on the approach first. The interface is being redesigned, so large visual changes to the current one are unlikely to be merged, and features from later roadmap phases need a discussion first.

## Reporting a bug

Say which platform and version, which device and brand (and Android version), what you did, what you expected and what happened. Logs help most: the desktop app exports them from Settings or the activity log, and the Android app shares them from its activity log. Logs contain device names, device IDs and local IP addresses, so remove those before attaching a log to a public issue.

## Building and testing

The [README](README.md#building-from-source) lists what each part needs. Each component's own README has the full detail.

### Core and command-line client

The root Cargo workspace holds `core/` and `cli/`.

```sh
cargo build
cargo test --workspace                                       # unit and integration tests, about 1.5 minutes
cargo ndk -t arm64-v8a --platform 29 check -p axihub-core    # type-check the core for Android
```

- The integration tests run several real hubs in one process. `core/tests/discovery.rs` needs multicast on a LAN interface. Set `AXIHUB_TEST_LOG=1` and add `-- --nocapture` to see the hubs' logs.
- `axihub-cli` drives the core from a terminal and is the easiest second device. Give it its own data folder, for example `cargo run -p axihub-cli -- --data-dir <folder> shell`; its `shell` mode covers every command, including the everyday-sync ones (`cli/src/usage.txt`).

### Desktop app

```sh
cd desktop
pnpm install
pnpm check            # type-check, lint and unit tests of the interface
pnpm dev:mock         # the interface in a browser with simulated devices; nothing touches the network
pnpm tauri dev        # the app in its own window, on the real core
```

For the Rust shell, run `cargo clippy --all-targets` and `cargo test` in `desktop/src-tauri/`. To run a second copy with its own identity, set `AXIHUB_DATA_DIR` to a folder (the app is single-instance, so stop the normal copy first), or use `axihub-cli` as the other device. Debug builds have a hidden **Platform checks** page (`Ctrl+Shift+D`) that drives each Windows platform piece on its own.

### Android app

```powershell
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -Test      # core, bindings, APK and unit tests
powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -SkipRust  # after Kotlin-only changes
```

- Run it without `-SkipRust` after any change in `core/`: the Kotlin bindings must come from the same build as the native library.
- Debug builds copy the activity log to logcat: `adb logcat -s AxiHub`.
- Settings > Developer > "Demo data for everyday sync" (debug builds) runs the interface on sample data without another device.

### Device tools

```sh
cd devicetools
cargo clippy --all-targets
cargo test            # runs against a fake adb and a fake scrcpy; no device needed
```

`devicetools` and `desktop/src-tauri` are separate Cargo projects, not members of the root workspace.

## How the design documents are used

The documents in [`docs/`](docs/README.md) were written before the code and are kept up to date with it.

- **01 to 07** are the design: vision and scope, feasibility research, architecture, protocol, features, roadmap, and the decision log. Findings are dated and say whether they were observed on a device or taken from a source. If your change settles an open question or changes a decision, update [07](docs/07-decisions-and-open-questions.md) and, if it affects the plan, [06](docs/06-roadmap.md). Some documents mention `spikes/`, the throwaway experiments of phase 0; they are not part of this repository, and their results are summarised in 02 and 06.
- **[04 Protocol](docs/04-protocol.md)** is the wire protocol. New messages are added there. Peers ignore unknown messages and fields, and each capability carries its own version, so the protocol can grow without breaking older devices. It stays unstable (`axihub/0`) until it is frozen as `axihub/1`.
- **[08 App contract](docs/08-app-contract.md) and [09 Phase 2 contract](docs/09-phase2-contract.md)** define the interface between the core and the apps: every type, command and event, with the same names everywhere. They let the core and the apps be built at the same time. The core implements them, with the types in `core/src/types.rs` and nowhere else. The desktop interface mirrors them in `desktop/src/api/contract.ts`, behind which sit the real backend and the mock. The Android app reaches them through its gateways over the generated Kotlin bindings.

A change to that interface updates, in the same pull request, the contract document, the core, `contract.ts` and the desktop mock, and the Android gateways. When the core has a good reason to differ from the contract, the contract is changed to match and the apps follow.

## Conventions

- **Capabilities, not platforms.** A feature is a capability with a source and a sink role. The core checks on every message, sent or received, that the other device announced the counterpart role and that the user has not switched the capability off for it. The apps decide what to show from the capabilities the core reports (`desktop/src/lib/features.ts`, `android/app/src/main/kotlin/dev/axihub/sync/Features.kt`), never from platform names. [core/README.md](core/README.md#the-capability-framework-capsrs-streamsrs) lists the steps for adding a capability.
- **The core knows no operating system.** Platform work happens in the apps, behind traits the core defines (`SecretStore`, `StatusProvider`, `TransferSource`, `TransferWriter`). Data crossing the interface is plain JSON-serialisable data with `snake_case` names and times in Unix milliseconds; errors are `{kind, message}`.
- **Desktop interface.** The interface talks only to `HubApi`, `ShellApi` and `ScreenApi`. The mock supports whatever the real backend does, and simulated data is always visibly marked.
- **Android.** The interface never calls the core directly; it reads state from the controllers and calls their actions. Blocking core calls run on `Dispatchers.IO`. No Google Play services or Firebase, directly or through a dependency: Huawei devices have none.
- **A manual fallback for everything that needs adb.** Anything that relies on adb or a shell helper also has a way to work without it, even if it is slower.
- **No code from GPL projects.** Projects such as KDE Connect and Sefirah are good references, but their code is not copied. When an approach follows another project, say so in a comment.
- **Dependencies.** A new dependency needs a permissive licence or MPL-2.0, and an entry in [THIRD-PARTY.md](THIRD-PARTY.md) if it adds something notable.
- **Vendored crates.** Changes in `vendor/` are marked `AxiHub patch` in the source and listed in that folder's `PATCH.md`. `desktop/src-tauri/Cargo.toml` repeats the root `[patch.crates-io]` entry; keep them in step.
- **Formatting.** There is no formatter configuration yet. Match the style of the code around your change, and keep `cargo clippy --all-targets` and `pnpm lint` free of new warnings.
- **Say how you checked it.** Documents and READMEs are written in plain English. When one says something works, it says how and where that was checked. The component READMEs keep "Verified, and where" tables that separate real devices, fakes and mocks; keep them honest when you change behaviour.

## Pull requests

- Keep each pull request to one change, and describe what you changed and how you tested it: which platform, which devices, and whether on real hardware or with the mock.
- Update the relevant README, contract or design document in the same pull request.
- Contributions are accepted under the [Apache License 2.0](LICENSE), as section 5 of the licence describes. There is no separate contributor agreement.
