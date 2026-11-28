//! Call sound on this PC (design spec 3.5): the computer as the phone's Bluetooth hands-free device,
//! through `axihub-phoneline` (phoneline/INTEGRATION.md).
//!
//! - **Which backend.** `AXIHUB_PHONELINE` decides as the crate defines it: `fake:<scenario>` runs
//!   the in-process fake (UI work and tests without a phone; its controls stay reachable here),
//!   `helper:<path>` a helper at that path. Unset, the helper shipped with the app
//!   (`<resources>/phoneline/axihub-phoneline-host.exe`), which carries the package identity the
//!   phone-line API needs; the shell itself never calls `Windows.ApplicationModel.Calls`. The helper
//!   is started when the user opens the call-sound setup or has set it up before, never at a plain
//!   start; a lost helper is started again with a back-off.
//! - **Setup** ([`setup`]): the second step of the card, "Let AxiHub use the phone line": the
//!   identity package is registered for the user when it is not (the one step that changes system
//!   state, and only from this user action), then the phone is registered and connected, and the
//!   choice of phone line is remembered for that paired device (`shell.json`). "Not now" is
//!   remembered too.
//! - **State to the UI**: [`CallAudioView`] as `call_audio_changed` after every change, and the
//!   crate's own events as `phoneline_event`.
//! - **Matching a phone line to a paired phone**: the remembered choice, else the only line, else
//!   a line with the same name (Android hides its Bluetooth address from apps, so there is no key).

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use axihub_phoneline::{
    AudioTarget, BackendChoice, Environment, FakeBackend, FakeConfig, LineCall, PhoneLineBackend, PhoneLineEvent, PhoneState, PhoneStatus,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::system;
use crate::phase2::report;

pub const CALL_AUDIO_CHANGED: &str = "call_audio_changed";
pub const PHONELINE_EVENT: &str = "phoneline_event";

/// How the backend was chosen, for the UI and the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum BackendMode {
    /// The in-process fake (`AXIHUB_PHONELINE=fake:<scenario>`).
    Fake { scenario: String },
    /// A helper process.
    Helper { path: String },
}

/// What the UI needs to draw the call-sound card, the "Hear it on" control and the call window's
/// lines: the backend's environment, every phone line, the calls on them, and the user's choices.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CallAudioView {
    /// The backend runs (it may still say it cannot carry calls: see `problem`).
    pub running: bool,
    pub mode: Option<BackendMode>,
    pub environment: Option<Environment>,
    /// Why call sound cannot work here (no Bluetooth, no helper, no identity, unsupported).
    pub problem: Option<String>,
    pub phones: Vec<PhoneStatus>,
    /// Calls on each phone line.
    pub calls: BTreeMap<String, Vec<LineCall>>,
    /// Paired device id -> phone line id.
    pub lines: BTreeMap<String, String>,
    /// Paired devices whose calls the user keeps on the phone ("Not now").
    pub declined: Vec<String>,
    /// A setup step running (`device_id`), so the card can show it busy.
    pub busy: Option<String>,
}

#[derive(Default)]
struct Inner {
    backend: Option<Arc<dyn PhoneLineBackend>>,
    fake: Option<Arc<FakeBackend>>,
    mode: Option<BackendMode>,
    environment: Option<Environment>,
    problem: Option<String>,
    phones: Vec<PhoneStatus>,
    calls: HashMap<String, Vec<LineCall>>,
    busy: Option<String>,
    starting: bool,
    restarts: u32,
}

#[derive(Default)]
pub struct CallAudio {
    inner: Mutex<Inner>,
}

pub fn init(app: &AppHandle) {
    app.manage(CallAudio::default());
    // A fake asked for, or a phone line set up before: start now. Otherwise wait for the user.
    let fake = matches!(BackendChoice::from_env(), BackendChoice::Fake(_));
    if fake || !system::load_prefs(app).call_lines.is_empty() {
        start(app);
    }
}

fn helper_folder(app: &AppHandle) -> Option<PathBuf> {
    app.path().resource_dir().ok().map(|d| d.join("phoneline"))
}

/// Starts the backend unless it runs or is starting. Blocking work happens on a worker thread.
pub fn start(app: &AppHandle) {
    {
        let state = app.state::<CallAudio>();
        let mut i = state.inner.lock().unwrap();
        if i.backend.is_some() || i.starting {
            return;
        }
        i.starting = true;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let opened = open_backend(&app);
        let state = app.state::<CallAudio>();
        let mut i = state.inner.lock().unwrap();
        i.starting = false;
        match opened {
            Ok((backend, fake, mode)) => {
                i.environment = Some(backend.environment());
                i.problem = i.environment.as_ref().and_then(|e| e.problem.clone());
                i.phones = backend.list_phones().unwrap_or_default();
                i.calls.clear();
                let ids: Vec<String> = i.phones.iter().map(|p| p.id.clone()).collect();
                for id in ids {
                    if let Ok(c) = backend.calls(&id) {
                        i.calls.insert(id, c);
                    }
                }
                i.backend = Some(backend.clone());
                i.fake = fake;
                i.mode = Some(mode);
                drop(i);
                follow(&app, backend);
            }
            Err(message) => {
                i.problem = Some(message);
                drop(i);
            }
        }
        emit(&app);
    });
}

type Opened = (Arc<dyn PhoneLineBackend>, Option<Arc<FakeBackend>>, BackendMode);

fn open_backend(app: &AppHandle) -> Result<Opened, String> {
    match BackendChoice::from_env() {
        BackendChoice::Fake(scenario) => {
            let cfg = FakeConfig::scenario(&scenario).ok_or_else(|| format!("There is no phone-line fake called {scenario:?}."))?;
            let fake = Arc::new(FakeBackend::new(cfg));
            Ok((fake.clone(), Some(fake), BackendMode::Fake { scenario }))
        }
        BackendChoice::Helper { exe, args } => {
            let b = axihub_phoneline::HelperBackend::spawn(&exe, &args).map_err(|e| e.to_string())?;
            Ok((Arc::new(b), None, BackendMode::Helper { path: exe.display().to_string() }))
        }
        // The shell has no package identity: the system backend here would only ever report
        // `no_identity`, so the helper that ships with the app stands in for it.
        BackendChoice::System => {
            let folder = helper_folder(app).ok_or("AxiHub could not find its own folder.")?;
            let exe = folder.join("axihub-phoneline-host.exe");
            if !cfg!(windows) {
                return Err("Call sound through this computer is not available on Linux yet. You can still answer on the phone, decline and silence calls from here.".into());
            }
            if !exe.exists() {
                return Err("The part of AxiHub that carries call sound is not installed with this copy, so calls stay on the phone.".into());
            }
            let b = axihub_phoneline::HelperBackend::spawn(&exe, &[]).map_err(|e| e.to_string())?;
            Ok((Arc::new(b), None, BackendMode::Helper { path: exe.display().to_string() }))
        }
    }
}

/// Forwards the backend's events, keeps the cache, and restarts a lost helper.
fn follow(app: &AppHandle, backend: Arc<dyn PhoneLineBackend>) {
    let rx = backend.subscribe();
    let app = app.clone();
    std::thread::spawn(move || {
        for event in rx.iter() {
            let _ = app.emit(PHONELINE_EVENT, &event);
            let state = app.state::<CallAudio>();
            let lost = {
                let mut i = state.inner.lock().unwrap();
                match &event {
                    PhoneLineEvent::PhoneAdded { phone } | PhoneLineEvent::PhoneChanged { phone } => {
                        match i.phones.iter_mut().find(|p| p.id == phone.id) {
                            Some(p) => *p = phone.clone(),
                            None => i.phones.push(phone.clone()),
                        }
                        false
                    }
                    PhoneLineEvent::PhoneRemoved { phone_id } => {
                        i.phones.retain(|p| &p.id != phone_id);
                        i.calls.remove(phone_id);
                        false
                    }
                    PhoneLineEvent::CallsChanged { phone_id, calls } => {
                        i.calls.insert(phone_id.clone(), calls.clone());
                        false
                    }
                    PhoneLineEvent::BackendLost { message } => {
                        i.backend = None;
                        i.problem = Some(format!("The call sound helper stopped: {message}"));
                        true
                    }
                }
            };
            emit(&app);
            if lost {
                let restarts = {
                    let mut i = state.inner.lock().unwrap();
                    i.restarts += 1;
                    i.restarts
                };
                let wait = Duration::from_secs((2u64 << restarts.min(5)).min(60));
                report(&app, "calls", format!("the phone-line helper stopped; starting it again in {} s", wait.as_secs()));
                std::thread::sleep(wait);
                start(&app);
                break;
            }
        }
    });
}

pub fn view(app: &AppHandle) -> CallAudioView {
    let prefs = system::load_prefs(app);
    let state = app.state::<CallAudio>();
    let i = state.inner.lock().unwrap();
    CallAudioView {
        running: i.backend.is_some(),
        mode: i.mode.clone(),
        environment: i.environment.clone(),
        problem: i.problem.clone(),
        phones: i.phones.clone(),
        calls: i.calls.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        lines: prefs.call_lines,
        declined: prefs.call_sound_declined,
        busy: i.busy.clone(),
    }
}

pub fn emit(app: &AppHandle) {
    let _ = app.emit(CALL_AUDIO_CHANGED, view(app));
}

fn backend(app: &AppHandle) -> Option<Arc<dyn PhoneLineBackend>> {
    app.state::<CallAudio>().inner.lock().unwrap().backend.clone()
}

/// The fake, when it runs (dev: it stands in for what the phone does over Bluetooth).
pub fn fake(app: &AppHandle) -> Option<Arc<FakeBackend>> {
    app.state::<CallAudio>().inner.lock().unwrap().fake.clone()
}

/// The phone line that carries a paired phone's calls, when it is connected now.
pub fn connected_line(app: &AppHandle, device_id: &str) -> Option<(Arc<dyn PhoneLineBackend>, String)> {
    let line = system::load_prefs(app).call_lines.get(device_id).cloned()?;
    let state = app.state::<CallAudio>();
    let i = state.inner.lock().unwrap();
    let phone = i.phones.iter().find(|p| p.id == line)?;
    (phone.state == PhoneState::Connected).then(|| (i.backend.clone(), line)).and_then(|(b, l)| b.map(|b| (b, l)))
}

/// Which phone line a paired phone probably is: the only one, or the one with its name.
pub fn guess_line(phones: &[PhoneStatus], device_name: &str) -> Option<String> {
    if phones.len() == 1 {
        return Some(phones[0].id.clone());
    }
    let want = device_name.trim().to_lowercase();
    phones.iter().find(|p| p.name.trim().to_lowercase() == want).map(|p| p.id.clone())
}

/// "Let AxiHub use the phone line": registers the identity package when needed (helper only),
/// asks Windows for access, registers and connects the phone, and remembers it for the device.
/// Changes system state; runs only from the user's click.
pub fn setup(app: &AppHandle, device_id: &str, phone_id: &str) -> Result<PhoneStatus, String> {
    start(app);
    {
        let state = app.state::<CallAudio>();
        state.inner.lock().unwrap().busy = Some(device_id.to_string());
    }
    emit(app);
    let result = (|| {
        let mode = app.state::<CallAudio>().inner.lock().unwrap().mode.clone();
        if let Some(BackendMode::Helper { .. }) = mode {
            ensure_package(app)?;
        }
        let b = wait_for_backend(app)?;
        b.register(phone_id).map_err(|e| e.to_string())?;
        let status = b.connect(phone_id).map_err(|e| e.to_string())?;
        system::update_prefs(app, |p| {
            p.call_lines.insert(device_id.to_string(), phone_id.to_string());
            p.call_sound_declined.retain(|d| d != device_id);
        })?;
        Ok(status)
    })();
    app.state::<CallAudio>().inner.lock().unwrap().busy = None;
    emit(app);
    result
}

/// The identity package, registered for this user when it is not. The helper's folder holds the
/// signed package (phoneline/INTEGRATION.md, "Bundling").
fn ensure_package(app: &AppHandle) -> Result<(), String> {
    let status = axihub_phoneline::package::status().map_err(|e| e.to_string())?;
    if !status.registrations.is_empty() {
        return Ok(());
    }
    let folder = helper_folder(app).ok_or("AxiHub could not find its own folder.")?;
    let msix = folder.join("AxiHub.PhoneLine.msix");
    if !msix.exists() {
        return Err("The package that lets AxiHub use the phone line is not installed with this copy.".into());
    }
    axihub_phoneline::package::register(&msix, &folder).map_err(|e| e.to_string())
}

fn wait_for_backend(app: &AppHandle) -> Result<Arc<dyn PhoneLineBackend>, String> {
    for _ in 0..60 {
        if let Some(b) = backend(app) {
            return Ok(b);
        }
        let i = app.state::<CallAudio>();
        let i = i.inner.lock().unwrap();
        if !i.starting {
            if let Some(p) = &i.problem {
                return Err(p.clone());
            }
        }
        drop(i);
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("The call sound helper did not start.".into())
}

/// "Not now: answer on the phone".
pub fn decline(app: &AppHandle, device_id: &str) -> Result<(), String> {
    system::update_prefs(app, |p| {
        if !p.call_sound_declined.iter().any(|d| d == device_id) {
            p.call_sound_declined.push(device_id.to_string());
        }
    })?;
    emit(app);
    Ok(())
}

/// "Set up again" / turning call sound off for a phone: the line is released for other apps.
pub fn forget(app: &AppHandle, device_id: &str) -> Result<(), String> {
    let line = system::load_prefs(app).call_lines.get(device_id).cloned();
    if let (Some(line), Some(b)) = (line, backend(app)) {
        let _ = b.unregister(&line);
    }
    system::update_prefs(app, |p| {
        p.call_lines.remove(device_id);
        p.call_sound_declined.retain(|d| d != device_id);
    })?;
    emit(app);
    Ok(())
}

/// The live call on a phone line that matches a hub call (by number; the ids differ between the two
/// routes), or the only live one.
pub fn matching_call(calls: &[LineCall], number: Option<&str>) -> Option<String> {
    let live: Vec<&LineCall> = calls.iter().filter(|c| c.status.is_live()).collect();
    let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
    if let Some(n) = number.map(digits).filter(|n| n.len() >= 4) {
        if let Some(c) = live.iter().find(|c| c.number.as_deref().map(digits).is_some_and(|m| m.ends_with(&n) || n.ends_with(&m))) {
            return Some(c.id.clone());
        }
    }
    (live.len() == 1).then(|| live[0].id.clone())
}

pub fn line_calls(app: &AppHandle, phone_id: &str) -> Vec<LineCall> {
    app.state::<CallAudio>().inner.lock().unwrap().calls.get(phone_id).cloned().unwrap_or_default()
}

pub fn to_target(pc: bool) -> AudioTarget {
    if pc {
        AudioTarget::Pc
    } else {
        AudioTarget::Phone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axihub_phoneline::{AudioRoute, CallDirection, CallStatus};

    fn phone(id: &str, name: &str) -> PhoneStatus {
        PhoneStatus {
            id: id.into(),
            name: name.into(),
            address: None,
            state: PhoneState::NotRegistered,
            detail: String::new(),
            registered: None,
            connected: None,
            access: None,
            audio_routing: None,
            in_band_ringing: None,
            line: None,
            last_error: None,
        }
    }

    fn call(id: &str, number: &str, status: CallStatus) -> LineCall {
        LineCall {
            id: id.into(),
            phone_id: "p".into(),
            status,
            direction: CallDirection::Incoming,
            number: Some(number.into()),
            name: None,
            audio: AudioRoute::Phone,
            muted: false,
            hold_supported: None,
            started_at: None,
        }
    }

    #[test]
    fn a_line_is_matched_by_being_the_only_one_or_by_name() {
        assert_eq!(guess_line(&[phone("a", "Anything")], "Pixel phone").as_deref(), Some("a"));
        assert_eq!(guess_line(&[phone("a", "Work"), phone("b", "pixel phone ")], "Pixel phone").as_deref(), Some("b"));
        assert_eq!(guess_line(&[phone("a", "Work"), phone("b", "Other")], "Pixel phone"), None);
        assert_eq!(guess_line(&[], "Pixel phone"), None);
    }

    #[test]
    fn hub_calls_find_their_line_call_by_number() {
        let calls = vec![call("1", "+1 555 0142", CallStatus::Incoming), call("2", "+1 555 0187", CallStatus::Talking)];
        assert_eq!(matching_call(&calls, Some("+15550187")).as_deref(), Some("2"));
        assert_eq!(matching_call(&calls, Some("555 0142")).as_deref(), Some("1"));
        assert_eq!(matching_call(&calls, None), None);
        let one = vec![call("9", "+1 555 0199", CallStatus::Incoming), call("8", "+1 555 0100", CallStatus::Ended)];
        assert_eq!(matching_call(&one, None).as_deref(), Some("9"));
    }
}
