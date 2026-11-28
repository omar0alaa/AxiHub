# Wiring axihub-phoneline into the desktop shell

For the agent that adds calls to `desktop/`. Read README.md first for the API and the identity decision.

## Dependency

In `desktop/src-tauri/Cargo.toml`:

```toml
# Phase 4: call audio over Bluetooth hands-free (../../phoneline). Without its CLI.
axihub-phoneline = { path = "../../phoneline", default-features = false }
```

It uses `windows` 0.62 like the shell, so no second copy compiles. The library pulls no async runtime.

## Which backend, and how to start it

| Situation | Choice |
|---|---|
| Release and normal development on Windows | `BackendChoice::Helper { exe: <folder>\axihub-phoneline-host.exe, args: vec![] }`. The helper has the identity; the shell does not |
| UI work and tests without a phone | `FakeBackend::new(FakeConfig::scenario("ready").unwrap())` in process. Keep the `Arc<FakeBackend>` to drive `ring`, `remote_answer`, `drop_link` and so on from a dev menu |
| Selected at run time | `BackendChoice::from_env()`: `AXIHUB_PHONELINE=fake`, `fake:<scenario>`, `helper:<path>`, or unset |
| Linux, for now | `open_system()` returns an `UnsupportedBackend`; show its `environment().problem` |

Never use `BackendChoice::System` in the shell on Windows: the shell process has no package identity, so it would only ever report `no_identity`.

Start-up when the user turns calls on for a phone (all of this blocks; run it in `tauri::async_runtime::spawn_blocking`):

1. `package::status()`. If `registrations` is empty, call `package::register(<folder>\AxiHub.PhoneLine.msix, <folder>)` with absolute paths. On `Error::Package` show the message (it carries Microsoft's advice for the code, for example an untrusted certificate). If a registration exists with a lower version than the one shipped, `package::unregister()` then `register` again (the phone has to be registered again afterwards).
2. `HelperBackend::spawn(<folder>\axihub-phoneline-host.exe, &[])`. It waits up to 15 s for the helper's greeting, which carries the helper's `Environment`. If `environment().identity` is `None`, the package is not working: show `problem`.
3. `list_phones()`, pick the phone, `register(id)` (asks for access first), then `connect(id)`. On `access_denied` show the message: it tells the user to turn calls off in Phone Link or re-pair.
4. Keep the `HelperBackend` for the session. On `PhoneLineEvent::BackendLost`, drop it and spawn a new one (with a back-off).

`<folder>` is where the installer puts the helper (see Bundling). Turning calls off: `unregister(id)` releases the phone for Phone Link; keep the package. Uninstall removes the package (`package/installer-hooks.nsh`).

## Events to forward to the web view

Subscribe once and forward everything, on a plain thread (the receiver blocks):

```rust
let rx = backend.subscribe();
let app = app_handle.clone();
std::thread::spawn(move || {
    for event in rx.iter() {
        let _ = app.emit("phoneline://event", &event);
    }
});
```

| Event | UI |
|---|---|
| `phone_added`, `phone_changed`, `phone_removed` | The calls section of the phone's tab: `state`, `detail`, `last_error`, whether the "use this computer for calls" switch can be on |
| `calls_changed` | The incoming-call window (a call with `status: "incoming"`), the in-call controls (answer, decline, hang up, mute, "audio: this computer / phone" switch) |
| `backend_lost` | Restart the helper; show calls as unavailable meanwhile |

Use `environment().capabilities` to hide what cannot work (no disconnect on Windows).

## Commands to expose

Thin `#[tauri::command]` wrappers, each in `spawn_blocking`, returning `Result<T, axihub_phoneline::Error>` (it serialises as `{ kind, message }` like devicetools' errors): `phoneline_environment`, `phoneline_list`, `phoneline_register`, `phoneline_unregister`, `phoneline_connect`, `phoneline_calls`, `phoneline_answer { phone, call, audio }`, `phoneline_reject`, `phoneline_hang_up`, `phoneline_dial { phone, number, audio }`, `phoneline_route_audio { phone, call, to }`, `phoneline_set_muted`.

## Threading and apartments

- Every trait method blocks (WinRT `.join()` inside). Call them from `spawn_blocking` or a worker thread, never from the Tauri main thread or an async task's executor thread.
- The Windows implementation runs all WinRT work on its own thread in the multithreaded apartment (`RoInitialize(RO_INIT_MULTITHREADED)`), and owns every WinRT object there; methods post jobs to it. That is why it is safe to call from any thread, including an STA one. The shell's main thread is an STA (WebView2 and OLE); do not call `Windows.ApplicationModel.Calls` from the shell directly.
- With the helper the shell does no WinRT calls for calls at all: `HelperBackend` is pipes and a reader thread.
- `HelperBackend` may be called from several threads at once; the helper answers requests one at a time, in order, so a slow `connect` delays the next request (events keep flowing meanwhile).

## The helper process

- `axihub-phoneline-host.exe` is a GUI-subsystem program (no console window ever), started with piped stdin/stdout and `CREATE_NO_WINDOW`. It exits when its stdin closes, so it never outlives the shell; `HelperBackend`'s `Drop` closes stdin, waits 1 s, then kills it.
- Protocol: JSON lines, documented at the top of `src/protocol.rs`, version 1 (checked in the greeting).
- When Windows starts the helper itself for a phone call (the package's `windows.phoneCallActivation` extension), it exits at once. The shell's own helper sees the call through `calls_changed`. AxiHub must therefore be running (autostart) to show calls.
- `args: vec!["--fake".into(), "ready".into()]` runs the fake inside the helper, to test the pipe path without a phone.

## Bundling

1. Build the helper in `desktop/build-release.ps1` with the same `--remap-path-prefix` flags: `cargo build --release --bin axihub-phoneline-host` in `phoneline/`.
2. Run `phoneline/package/build-package.ps1 -SkipCargo -Publisher '<release certificate Subject>' -Version <x.y.z.0> -CertificatePath <pfx> -CertificatePassword <secure>` so the exe gets the manifest with the release publisher and the `.msix` is signed. Raise the package version whenever the manifest changes.
3. Ship `out\ext\axihub-phoneline-host.exe`, `out\ext\phoneline-assets\*` and `out\AxiHub.PhoneLine.msix` in a `phoneline\` subfolder of the install folder, through Tauri resources, for example:
   ```json
   "resources": {
     "../../phoneline/package/out/ext/axihub-phoneline-host.exe": "phoneline/axihub-phoneline-host.exe",
     "../../phoneline/package/out/ext/phoneline-assets/": "phoneline/phoneline-assets/",
     "../../phoneline/package/out/AxiHub.PhoneLine.msix": "phoneline/AxiHub.PhoneLine.msix"
   }
   ```
   `<folder>` above is then `<install folder>\phoneline` (resolve it with Tauri's resource directory API). Only that folder becomes the external location; AxiHub.exe stays without identity.
4. Add `package/installer-hooks.nsh` as `bundle.windows.nsis.installerHooks` so uninstall removes the package and updates stop a running helper.
5. Do not ship `axihub-phoneline.exe` (the CLI) in releases.

## Matching a hands-free phone to an AxiHub device

The hub knows the phone as an AxiHub device; Windows knows it as a Bluetooth hands-free device with a name and address. Android does not let apps read the phone's own Bluetooth address, so there is no automatic key. Offer the list from `list_phones()` in the phone's tab and remember the chosen `id` per AxiHub device (preselect a name match).

## Two routes for call control

The core's `calls_changed` (over the hub connection) and this crate's `calls_changed` (over Bluetooth) describe the same calls. Suggested rule:

- Show the hub's call list (it has contact names and history); use this crate's state for "is the audio on this computer" and for the controls when the phone is `connected`.
- Answer, hang up and dial through this crate when the phone is `connected` (the audio then comes to the PC); otherwise through the core (`call_action`, `dial`), where the audio stays on the phone.
- Match calls by number and start time; the ids differ between the two routes.
