# axihub-phoneline

Call audio for AxiHub: the computer becomes a paired phone's Bluetooth hands-free device, so a call can be answered, heard and spoken on the computer, and dialled from it.

Call state and control also travel over AxiHub's own connection to the phone (the core's `calls` messages, `docs/10-phase3-contract.md`). This crate is the other half: the Bluetooth hands-free link that carries the audio, plus answer, decline, hang up, dial, mute and audio routing through the phone line as a second route. On Windows it uses `Windows.ApplicationModel.Calls` (`PhoneLineTransportDevice`, `PhoneLine`, `PhoneCall`) through the `windows` crate. Windows' own Bluetooth stack carries the audio; the app only controls the call.

Standalone project, like `devicetools/`: its own `Cargo.toml`, not part of the root workspace, not yet wired into `desktop/` (see [INTEGRATION.md](INTEGRATION.md)).

| Part | Where |
|---|---|
| Platform-neutral API: the `PhoneLineBackend` trait, choosing a backend at run time | `src/backend.rs`, `src/model.rs`, `src/error.rs` |
| Windows implementation | `src/win/` |
| Scripted fake (no phone, no Bluetooth) | `src/fake.rs` |
| Helper process and its protocol | `src/protocol.rs`, `src/bin/axihub-phoneline-host.rs` |
| Package identity detection and the identity package | `src/identity.rs`, `src/package.rs`, `package/` |
| Command-line tool | `src/bin/axihub-phoneline.rs` |
| Tests | unit tests in each module; `tests/fake.rs` (state machine), `tests/protocol.rs`, `tests/cli.rs`, `tests/windows_probe.rs` |

```
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release          # target\release\axihub-phoneline.exe and axihub-phoneline-host.exe
```

## The API

Every method blocks and returns either the new state or an `Error` whose message can be shown to the user as it is (`kind()` gives a stable tag; errors serialise as `{ "kind", "message" }`). Everything is `Serialize` + `Deserialize` with snake_case names.

```rust
pub trait PhoneLineBackend: Send + Sync {
    fn environment(&self) -> Environment;          // identity, Windows build, API version, what works, why not
    fn list_phones(&self) -> Result<Vec<PhoneStatus>>;
    fn status(&self, phone: &str) -> Result<PhoneStatus>;
    fn request_access(&self, phone: &str) -> Result<PhoneStatus>;
    fn register(&self, phone: &str) -> Result<PhoneStatus>;   // asks for access first
    fn unregister(&self, phone: &str) -> Result<PhoneStatus>;
    fn connect(&self, phone: &str) -> Result<PhoneStatus>;
    fn disconnect(&self, phone: &str) -> Result<PhoneStatus>; // NotSupported on Windows
    fn calls(&self, phone: &str) -> Result<Vec<LineCall>>;
    fn answer(&self, phone: &str, call: Option<&str>, audio: Option<AudioTarget>) -> Result<LineCall>;
    fn reject(&self, phone: &str, call: Option<&str>) -> Result<()>;
    fn hang_up(&self, phone: &str, call: Option<&str>) -> Result<()>;
    fn dial(&self, phone: &str, number: &str, audio: Option<AudioTarget>) -> Result<Option<LineCall>>;
    fn route_audio(&self, phone: &str, call: Option<&str>, to: AudioTarget) -> Result<LineCall>; // pc | phone
    fn set_muted(&self, phone: &str, call: Option<&str>, muted: bool) -> Result<LineCall>;
    fn subscribe(&self) -> Subscription;           // std mpsc receiver of PhoneLineEvent
}
```

- **Phones** (`PhoneStatus`): paired phones that offer Bluetooth hands-free (the audio gateway role), with `id` (opaque, stable while paired), `name`, `address` (`AA:BB:CC:00:11:22`), `state`, a one-sentence `detail`, `registered`, `connected`, `access`, `audio_routing`, `in_band_ringing`, `line` and `last_error`.
- **States**: `unsupported`, `no_identity`, `access_denied`, `not_registered`, `registered`, `connecting`, `connected`, `error`.
- **Calls** (`LineCall`): `id`, `status` (`incoming`, `dialing`, `talking`, `held`, `ended`, `lost`), `direction`, `number`, `name`, `audio` (`pc`, `phone`, `unknown`), `muted`, `hold_supported`, `started_at`.
- **Events** (`PhoneLineEvent`, tagged `event`): `phone_added`, `phone_changed`, `phone_removed`, `calls_changed` (the whole list for one phone; an ended call appears once as `ended`, then disappears), `backend_lost` (the helper process ended). Snapshots, not deltas.
- **Choosing a backend**: `open(&BackendChoice)` with `System` (the real one, in this process), `Fake(scenario)`, or `Helper { exe, args }` (a helper process). `BackendChoice::from_env()` reads `AXIHUB_PHONELINE` = unset/`system`, `fake`, `fake:<scenario>` or `helper:<path>`.
- **Linux later**: a PipeWire hands-free implementation (`org.pipewire.Telephony`) goes behind the same trait, in its own `src/linux/` module, selected by `open_system()`. Until then Linux gets `UnsupportedBackend`, which lists no phones and explains itself in every error. `Capabilities::disconnect` exists for it (Windows cannot disconnect).

### The fake

`FakeBackend` follows the rules the Windows code follows (access before register, register before connect, one owner per phone, no disconnect) and adds controls for what only the phone or the network does in reality: `ring`, `remote_answer`, `remote_hang_up`, `drop_link`, `set_holder` (another app takes or releases the phone), `fail_next` (one-shot failure of any operation), `set_fault` (the `error` state), `add_phone`, `remove_phone`. Scenarios: `default`, `ready`, `two-phones`, `no-identity`, `held-by-other-app`, `unsupported`, `no-phones`, `no-audio-routing`, `linux-like` (`axihub-phoneline scenarios`). Fake phones are synthetic ("Pixel phone", `AA:BB:CC:00:11:22`).

### The command-line tool

```
axihub-phoneline [--fake[=SCENARIO]] [--helper EXE] [--phone P] [--call ID] [--json] <command>

  env  list  status  access  register  unregister  connect  disconnect  calls
  answer [--to pc|phone]  reject  hangup  dial <number> [--to pc|phone]  route <pc|phone>  mute  unmute
  watch                     print every change; type commands on stdin (`help`), including the fake's
                            ring, remote-answer, remote-hangup, drop, take <app>, release, fail <op>
  package status | register --msix F --external DIR | unregister
  scenarios
```

`--phone` takes the index from `list`, the id, the Bluetooth address or part of the name. Exit codes: 0 done, 1 failed, 2 no phone, 3 no package identity. Run without package identity, every command first prints what that means and what to do (whether the identity package is registered, and where the copy with identity is).

A whole call against the fake, as the test suite runs it:

```
printf 'register\nconnect\nring +15550100 Test caller\nanswer\nroute phone\nroute pc\nhangup\ndial +15550100\nremote-answer\nhangup\nquit\n' | axihub-phoneline --fake watch
```

## Package identity: the decision

The phone-line API works only for a process with **package identity** (spike S5: without it `RequestAccessAsync()` returns `DeniedBySystem` and `RegisterApp()` fails with `E_ACCESSDENIED`). The desktop app is a Tauri exe installed per user by an NSIS installer, without identity.

### Options

| | How the exe gets identity | Cost | Risk |
|---|---|---|---|
| A. Package the whole app as MSIX | The app is the package | Replace NSIS, the updater and autostart; packaged-app file and registry redirection apply to the web view's data | Large change to a working release process for one feature |
| B. Identity package on AxiHub.exe itself | A sparse package names the install folder; AxiHub.exe embeds a matching `msix` manifest | Same signing as C; merge the manifest into Tauri's | Identity changes the main app's behaviour: its toasts (`CreateToastNotifierWithId` with the installer shortcut's AUMID) would have to move to the package's AUMID, and the Tauri plugins are untested with identity. A wrong embedded manifest stops **AxiHub.exe** from starting at all (S5 saw Windows refuse to start an exe whose manifest named an invalid publisher). Windows' phone-call activation would start a second AxiHub |
| **C. Identity package on a small helper** (chosen) | The same sparse package names the folder of `axihub-phoneline-host.exe`, which embeds the `msix` manifest; the app starts it and talks JSON lines over stdin/stdout | One more process and a small protocol (`src/protocol.rs`, implemented and tested) | Contained: if identity is missing or broken, calls fail with an explanation and the rest of AxiHub is untouched |
| D. A full-MSIX companion ("AxiHub calls") | Its own package, installed separately (sideloaded or from the Store); the app reaches it through an app execution alias | A second install; a Store submission must justify the restricted capability | Kept as the fallback distribution route: the helper and protocol are the same |

**Chosen: C.** A sparse package ("package with external location") is what Microsoft documents for exactly this situation ("register a simple identity package in your existing installer without changing how or where you install your application"), S5 proved a sparse package gets `Allowed`, registers, connects and gets a Bluetooth line, and putting the identity on a helper keeps every identity side effect away from the main app. The helper is also where the WinRT objects live, so a WinRT failure cannot take the UI down.

### How it fits together

```
AxiHub.exe (no identity) --stdin/stdout JSON--> axihub-phoneline-host.exe (identity: AxiHub.PhoneLine)
                                                 \-- Windows.ApplicationModel.Calls --> BTAGService --> Bluetooth HFP --> phone
```

- `package/AppxManifest.xml`: `Identity Name="AxiHub.PhoneLine"`, `uap10:AllowExternalContent`, two `Application`s (`PhoneLineHost`, `PhoneLineCli`) at `mediumIL`/`win32App`, capabilities `phoneCall`, `phoneLineTransportManagement`, `runFullTrust`, `unvirtualizedResources`, `bluetooth`, `radios`, and the `windows.phoneCallActivation` extension on the helper. This is the spike's working sparse manifest plus Microsoft's template's `unvirtualizedResources`. Not declared: `phoneCallSystem` (S5: not needed) and `phoneCallHistory` (the `PhoneLine` reference lists it, but S5 enumerated lines without it).
- `package/exe.manifest.template`: the `msix` element embedded in both exes (`publisher`, `packageName`, `applicationId` must match the package exactly). An exe carrying it starts normally when the package is not registered (verified with the built exes).
- `package/build-package.ps1`: builds both exes, embeds the manifest with `mt.exe` (merging with an existing one), stages `out\layout` and `out\ext`, packs `out\AxiHub.PhoneLine.msix` with `makeappx /nv` (which validates the manifest), and signs it when given a `.pfx`. It installs nothing.
- `package/register-dev.ps1`, `register.ps1`, `unregister.ps1`, `trust-certificate.ps1`, `new-dev-certificate.ps1`: the steps that change system state, prepared and not run. `installer-hooks.nsh`: NSIS hooks that remove the package on uninstall.
- In the library: `identity::current()` (the process's identity, via `GetCurrentPackageFullName`), `package::status()` (read-only: is `AxiHub.PhoneLine` registered for this user, where is its external location, is this exe in it), `package::register(msix, folder)` and `package::unregister()` (`PackageManager.AddPackageByUriAsync` with `ExternalLocationUri` / `RemovePackageAsync`, with Microsoft's documented error codes turned into advice).

### Signing

A sparse package must be registered one of two ways:

| Route | What it needs | Who it suits |
|---|---|---|
| Loose, unsigned: `Add-AppxPackage -Register AppxManifest.xml -ExternalLocation <folder>` | **Developer Mode** on (a system-wide switch that lets any loose, unsigned app package be registered) and a plain-CN publisher | The developer's own machine. This is how S5 ran |
| Signed `.msix`: `Add-AppxPackage -Path pkg.msix -ExternalLocation <folder>`, or `PackageManager.AddPackageByUriAsync` | The `.msix` signed with a certificate whose Subject equals the package `Publisher`, and that certificate trusted on the computer. Per user: no elevation | Anyone installing a release |

The unsigned shortcut Windows 11 offers (`-AllowUnsigned` with the "unsigned package" OID publisher) does not work here: it needs an elevated, all-users install for executable content, and S5 found Windows refuses to start an exe whose embedded manifest names the OID publisher.

What the certificate choice means for someone installing a release:

- **Publicly trusted code-signing certificate** (a CA-issued OV certificate, or Microsoft's Azure Trusted Signing service; check its current eligibility rules for individuals and countries): nothing to trust, no elevation, no Developer Mode. The app registers the package silently when the user turns calls on. The same certificate can sign the installer and the exes (fewer SmartScreen warnings). **Recommended for releases.**
- **Self-signed certificate**: each computer must first trust the public `.cer`. Microsoft's current guide imports it into `Cert:\CurrentUser\TrustedPeople` (per user, no elevation; this machine has not tested it) or `Cert:\LocalMachine\TrustedPeople` (elevated, all users). The app could do the per-user import after asking. The trade-off: trusting it means Windows accepts any package signed with that key for that user, so the private key becomes a secret that matters on every user's computer; in a public repository it must never be committed (CI secret only). A leaked key would let someone sign packages those computers accept.
- **The publisher is part of the identity.** The package family name is derived from `Name` and `Publisher`, and Windows keeps a phone's registration per package family. Moving from the developer publisher (`CN=AxiHub Dev`) to a release certificate, or changing certificates later with a different Subject, makes a different package: the phone has to be unregistered from the old one and registered with the new one.

Not needed for the API itself (S5): a Limited Access Feature token, the `phoneCallSystem` capability, the `BypassRegistration` registry value, a window or UI thread. A Microsoft Store submission would have to justify `phoneLineTransportManagement` (a restricted capability; sideloading needs no approval).

## One-time setup

### For the developer (this machine, Developer Mode is already on)

1. Release spike S5's hold on the phone, or AxiHub.PhoneLine will get "access denied" for it (only one package can hold a phone): `s5calls unregister`. The spike's package can stay installed.
2. `powershell -ExecutionPolicy Bypass -File phoneline\package\build-package.ps1`
3. `powershell -ExecutionPolicy Bypass -File phoneline\package\register-dev.ps1`
4. Check: `phoneline\package\out\ext\axihub-phoneline.exe env` shows `package identity: yes, AxiHub.PhoneLine_0.1.0.0_neutral__...`. Use that copy (not `target\release\`) for everything with identity.

To rebuild after code changes: `unregister.ps1`, `build-package.ps1`, `register-dev.ps1` (a registered loose package locks its folder; the build script refuses to overwrite it). To undo everything: `axihub-phoneline unregister` (releases the phone), then `unregister.ps1`.

### For someone installing a release (once the desktop app is wired up)

With a publicly trusted certificate: install AxiHub, open the phone's tab, turn on "Calls on this computer". The app registers the identity package (no prompt), starts the helper, registers for the phone and connects. If Phone Link takes that phone's calls, the user is told to turn calls off in Phone Link (or remove and re-pair the phone). With a self-signed certificate there is one extra step before that: agree to trust AxiHub's certificate for this user.

## Proven, verified, unproven

**Proven by spike S5** (build 26200, a Bluetooth 4.0 USB dongle, Developer Mode, unsigned packages; see `docs/02-feasibility.md`):
- With identity (full and sparse package): `RequestAccessAsync() = Allowed`, `RegisterApp()` takes effect and persists across processes, `ConnectAsync() = true`, a Bluetooth `PhoneLine` with `CanDial=true` whose `TransportDeviceId` is the phone. Without identity: `DeniedBySystem`.
- Access is kept per `PhoneLineTransportDevice` object; the call order is access, register, connect on one object.
- One package per phone: a second package gets `DeniedBySystem` until the first calls `UnregisterApp()`, which frees the phone at once. Removing a package drops its registration.
- A real call: Windows started the test app through phone-call activation, the app saw the call as Talking with the caller's number, and two-way audio went through the PC. The call was answered on the phone, and its audio was moved to the PC from the phone's own call screen.

**Verified now** (this crate, build 26300 at the time of writing, no phone in range, no identity):
- `cargo test` (unit tests, fake state machine, helper protocol over in-process pipes and through the real host binary, the CLI end to end), `cargo clippy --all-targets -- -D warnings`, `cargo build --release`.
- The real backend without identity: it reads the build and `CallsPhoneContract 7`, lists the paired phone with its name and address, reads `IsRegistered`, `AudioRoutingStatus` and `InBandRingingEnabled` without identity, reports `no_identity`, and refuses register, connect and dial before reaching Windows. The CLI prints the explanation. `package::status()` lists the user's packages without elevation.
- `makeappx` accepts the identity package manifest; both exes with the embedded `msix` manifest start normally while the package is not registered, and the host speaks the protocol over real pipes as a GUI-subsystem program.

**Unproven until the phone is back** (the test plan below covers each):
- This crate's Windows code with identity. It follows the spike's proven call order, but has not run with identity.
- The sparse package on build 26300. S5 proved it on 26200; 26300 is the build of the one public report where `RegisterApp()` had no effect (S5's inference: that report probably hit the per-object access rule).
- `ProcessorArchitecture="neutral"` (Microsoft's template; S5 used `x64`).
- Answering from the PC (`AcceptIncomingAsync`), declining, hanging up from the PC (`EndAsync`), moving audio on command (`ChangeAudioDeviceAsync`), mute, and dialling (`DialWithResultAsync`) from a process with no window. `PhoneLine.Dial` is documented as needing the foreground and is not used; `DialWithResultAsync` carries no such note.
- Whether `DialWithResultAsync` hands back the call (`DialedCall`), and how quickly `CallStateChanged`, `StatusChanged` and `AudioDeviceChanged` arrive.
- The undocumented `System.Devices.PhoneLineTransportDevice.Connected` property updating through the device watcher.
- The Phone Link conflict (inferred from two spike packages, not tested with Phone Link).
- The signed route: `AddPackageByUriAsync`, and trust through `CurrentUser\TrustedPeople`.
- What the GUI-subsystem helper does when Windows starts it through phone-call activation (it exits at once by design).

## Test plan for when the phone is back in range

Use `phoneline\package\out\ext\axihub-phoneline.exe` (below: `apl`) after the one-time setup. Add `--json` to any command for the full state, and keep a `watch` running in a second terminal to see events. Note results per step.

1. **Identity**: `apl env`. Pass: `package identity: yes`, `can: register, connect, calls, answer, hang up, dial, route audio, mute`, no `problem`.
2. **Phone listed**: `apl list`. Pass: the phone, state `not_registered`, its address. If missing: the phone's Bluetooth "Calls" toggle for this PC.
3. **Access**: `apl access`. Pass: `access: Allowed`. If `access_denied`: another package holds the phone (step 1 of setup) or Phone Link does (step 12).
4. **Register**: `apl register`. Pass: state `registered`.
5. **Connect**: `apl connect`. Pass: state `connected`, a `line:` with `can dial: yes`. Also check that the `watch` terminal shows `Connecting` then `Connected`.
6. **Watch**: in terminal B, `apl watch`. Leave it running.
7. **Incoming call, answer from the PC**: call the phone from another phone. Pass: `EVENT call ... Incoming from <number>`. In terminal A: `apl answer --to pc`. Pass: `Talking ... audio: this computer`; the caller hears you through the PC microphone and you hear them through the PC speakers.
8. **Move the audio**: `apl route phone`, then `apl route pc`. Pass: each prints the new `audio:` and terminal B shows the change; the sound moves between the phone's earpiece and the PC.
9. **Mute**: `apl mute`, `apl unmute`. Pass: the caller stops and resumes hearing you.
10. **Hang up from the PC**: `apl hangup`. Pass: the call ends on both phones; terminal B shows `Ended`, then `calls: none`.
11. **Decline**: call again; `apl reject`. Pass: the caller is sent to voicemail or hears a busy tone.
12. **Dial from the PC**: `apl dial <second phone's number> --to pc`. Pass: the second phone rings, `Dialing`, then `Talking` once answered, two-way audio through the PC. If it prints "dialling (Windows did not hand back the call...)", check `apl calls`. If dialling fails, note the error text.
13. **Answer on the phone itself** while connected: the call should appear as `Talking`; note where the audio is, then `apl route pc`.
14. **Through the helper**: `apl --helper phoneline\package\out\ext\axihub-phoneline-host.exe status` and `... calls` during a call. Pass: the same answers as in-process.
15. **Phone Link conflict**: `apl unregister` (pass: `not_registered`), then turn on calls in Phone Link and place a call there. Then `apl register`. Expected: `access_denied` with the "another app" explanation. Turn Phone Link's calls off (or remove and re-pair the phone), `apl register` again. Note whether re-pairing was needed.
16. **Link drop**: during step 5's connected state, turn Bluetooth off on the phone for 10 s and on again. Note the states `watch` shows, and whether `apl connect` brings it back.
17. **Phone-call activation**: with the helper not running, receive a call; note whether a window flashes or anything else visible happens.
18. **Undo**: `apl unregister`, then `phoneline\package\unregister.ps1`.

## Findings for the docs

- `PhoneLineTransportDevice` has **no disconnect**: only `Connect`/`ConnectAsync`. Releasing a phone is `UnregisterApp()`; otherwise the link stays until the phone or Bluetooth drops it. The API reports this as `not_supported`.
- **Audio routing is per call**: `PhoneCall.ChangeAudioDeviceAsync(LocalDevice | RemoteDevice)`. The transport device only reports whether the phone allows routing to the PC (`AudioRoutingStatus`, with a change event).
- API versions: `PhoneLineTransportDevice` arrived in CallsPhoneContract 5 (build 18362); `PhoneCall`, `GetAllActivePhoneCallsAsync`, `DialWithResultAsync`, `AudioRoutingStatus` and `InBandRingingEnabled` in contract 6 (build 20348). The crate requires 6, so Windows 11. This machine reports contract 7.
- `IsRegistered()`, `AudioRoutingStatus` and `InBandRingingEnabled` can be read without identity and without an access request; `IsRegistered()` is per package (false for an unpackaged process even while another package holds the phone).
- The phone's id is its hands-free device interface id; it contains the Bluetooth address. Whether it survives re-pairing is untested.
- Android hides a phone's own Bluetooth address from apps, so matching a hands-free phone to an AxiHub device needs the name or the user's choice, not the address.
- The machine moved from build 26200 (spike) to 26300 since S5; the sparse-package result has to be re-confirmed on 26300.
