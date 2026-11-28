//! The platform-neutral interface every implementation offers, the event fan-out they share,
//! and choosing an implementation at run time.
//!
//! All methods block (the Windows API is synchronous behind `.join()`), so call them from a
//! worker thread, never from a UI thread. Each returns either the new state or an [`Error`]
//! whose message can be shown to the user as it is.

use crate::error::{Error, Result};
use crate::model::{AudioTarget, Capabilities, Environment, BackendKind, LineCall, PhoneLineEvent, PhoneStatus};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// A stream of [`PhoneLineEvent`]s. Dropping it unsubscribes.
pub type Subscription = Receiver<PhoneLineEvent>;

/// Call audio for paired phones. `phone` arguments are [`PhoneStatus::id`] values; `call`
/// arguments are [`LineCall::id`] values, and `None` means "the call this operation obviously
/// means" (the ringing one for answer, the active one for hang up).
pub trait PhoneLineBackend: Send + Sync {
    /// What this backend found about the system: identity, OS build, API version, what works.
    fn environment(&self) -> Environment;

    /// Phones that can carry calls (paired, offering hands-free), with their state.
    fn list_phones(&self) -> Result<Vec<PhoneStatus>>;

    fn status(&self, phone: &str) -> Result<PhoneStatus>;

    /// Ask the system for access to the phone. Denial is an `Error::AccessDenied` (and the
    /// phone's state becomes `access_denied`).
    fn request_access(&self, phone: &str) -> Result<PhoneStatus>;

    /// Make this app the one that takes the phone's calls. Asks for access first. Persists
    /// across restarts until [`unregister`](Self::unregister).
    fn register(&self, phone: &str) -> Result<PhoneStatus>;

    /// Release the phone, so another app (Phone Link) can take its calls again.
    fn unregister(&self, phone: &str) -> Result<PhoneStatus>;

    /// Bring up the hands-free link. Needs the app to be registered.
    fn connect(&self, phone: &str) -> Result<PhoneStatus>;

    /// Drop the hands-free link but stay registered. Not available on Windows.
    fn disconnect(&self, phone: &str) -> Result<PhoneStatus>;

    /// The calls on the phone's line now.
    fn calls(&self, phone: &str) -> Result<Vec<LineCall>>;

    /// Answer the ringing call through the phone line; with `audio`, move its audio there
    /// afterwards when it is not already.
    fn answer(&self, phone: &str, call: Option<&str>, audio: Option<AudioTarget>) -> Result<LineCall>;

    /// Decline the ringing call.
    fn reject(&self, phone: &str, call: Option<&str>) -> Result<()>;

    fn hang_up(&self, phone: &str, call: Option<&str>) -> Result<()>;

    /// Place a call on the phone's line. Returns the call when the system hands it back.
    fn dial(&self, phone: &str, number: &str, audio: Option<AudioTarget>) -> Result<Option<LineCall>>;

    /// Move a call's audio to the computer or back to the phone.
    fn route_audio(&self, phone: &str, call: Option<&str>, to: AudioTarget) -> Result<LineCall>;

    fn set_muted(&self, phone: &str, call: Option<&str>, muted: bool) -> Result<LineCall>;

    /// Receive every change from now on.
    fn subscribe(&self) -> Subscription;
}

/// Fans events out to every live subscription; drops subscriptions whose receiver is gone.
#[derive(Default)]
pub struct EventHub {
    subs: Mutex<Vec<Sender<PhoneLineEvent>>>,
}

impl EventHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(&self) -> Subscription {
        let (tx, rx) = mpsc::channel();
        self.subs.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
        rx
    }

    pub fn emit(&self, event: PhoneLineEvent) {
        self.subs.lock().unwrap_or_else(|e| e.into_inner()).retain(|s| s.send(event.clone()).is_ok());
    }

    pub fn subscriber_count(&self) -> usize {
        self.subs.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// The backend for a platform with no implementation (Linux until the PipeWire one exists, or
/// Windows without the phone-line API). Everything fails with the same explanation; the
/// environment says why.
pub struct UnsupportedBackend {
    env: Environment,
    hub: EventHub,
}

impl UnsupportedBackend {
    pub fn new(mut env: Environment) -> Self {
        env.capabilities = Capabilities::none();
        if env.problem.is_none() {
            env.problem = Some(format!("Phone calls through this computer are not available on {} yet.", env.platform));
        }
        UnsupportedBackend { env, hub: EventHub::new() }
    }

    /// For the platform this was compiled for, with nothing probed.
    pub fn for_this_platform() -> Self {
        Self::new(Environment {
            backend: BackendKind::Unsupported,
            platform: std::env::consts::OS.to_string(),
            os_version: None,
            os_build: None,
            calls_contract: None,
            identity: None,
            developer_mode: None,
            phone_calls_consent: None,
            capabilities: Capabilities::none(),
            problem: None,
        })
    }

    fn err(&self) -> Error {
        Error::Unsupported(self.env.problem.clone().unwrap_or_default())
    }
}

impl PhoneLineBackend for UnsupportedBackend {
    fn environment(&self) -> Environment {
        self.env.clone()
    }
    fn list_phones(&self) -> Result<Vec<PhoneStatus>> {
        Ok(Vec::new())
    }
    fn status(&self, _phone: &str) -> Result<PhoneStatus> {
        Err(self.err())
    }
    fn request_access(&self, _phone: &str) -> Result<PhoneStatus> {
        Err(self.err())
    }
    fn register(&self, _phone: &str) -> Result<PhoneStatus> {
        Err(self.err())
    }
    fn unregister(&self, _phone: &str) -> Result<PhoneStatus> {
        Err(self.err())
    }
    fn connect(&self, _phone: &str) -> Result<PhoneStatus> {
        Err(self.err())
    }
    fn disconnect(&self, _phone: &str) -> Result<PhoneStatus> {
        Err(self.err())
    }
    fn calls(&self, _phone: &str) -> Result<Vec<LineCall>> {
        Err(self.err())
    }
    fn answer(&self, _phone: &str, _call: Option<&str>, _audio: Option<AudioTarget>) -> Result<LineCall> {
        Err(self.err())
    }
    fn reject(&self, _phone: &str, _call: Option<&str>) -> Result<()> {
        Err(self.err())
    }
    fn hang_up(&self, _phone: &str, _call: Option<&str>) -> Result<()> {
        Err(self.err())
    }
    fn dial(&self, _phone: &str, _number: &str, _audio: Option<AudioTarget>) -> Result<Option<LineCall>> {
        Err(self.err())
    }
    fn route_audio(&self, _phone: &str, _call: Option<&str>, _to: AudioTarget) -> Result<LineCall> {
        Err(self.err())
    }
    fn set_muted(&self, _phone: &str, _call: Option<&str>, _muted: bool) -> Result<LineCall> {
        Err(self.err())
    }
    fn subscribe(&self) -> Subscription {
        self.hub.subscribe()
    }
}

/// Which implementation to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendChoice {
    /// The real one for this platform, in this process (needs identity on Windows).
    System,
    /// The scripted fake, with a scenario name (see [`crate::fake::SCENARIOS`]).
    Fake(String),
    /// A helper process at this path, which runs the real implementation (or `--fake`).
    Helper { exe: PathBuf, args: Vec<String> },
}

/// The environment variable that selects the implementation at run time.
pub const BACKEND_ENV: &str = "AXIHUB_PHONELINE";

impl BackendChoice {
    /// Read [`BACKEND_ENV`]: unset, empty or `system` gives `System`; `fake` or
    /// `fake:<scenario>` gives the fake; `helper:<path>` a helper process.
    pub fn from_env() -> BackendChoice {
        Self::parse(&std::env::var(BACKEND_ENV).unwrap_or_default()).unwrap_or(BackendChoice::System)
    }

    pub fn parse(s: &str) -> Option<BackendChoice> {
        let s = s.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("system") {
            return Some(BackendChoice::System);
        }
        if s.eq_ignore_ascii_case("fake") {
            return Some(BackendChoice::Fake("default".into()));
        }
        if let Some(rest) = s.strip_prefix("fake:") {
            return Some(BackendChoice::Fake(if rest.is_empty() { "default".into() } else { rest.into() }));
        }
        if let Some(rest) = s.strip_prefix("helper:")
            && !rest.is_empty()
        {
            return Some(BackendChoice::Helper { exe: PathBuf::from(rest), args: Vec::new() });
        }
        None
    }
}

/// Open the chosen implementation.
pub fn open(choice: &BackendChoice) -> Result<Arc<dyn PhoneLineBackend>> {
    match choice {
        BackendChoice::System => Ok(open_system()),
        BackendChoice::Fake(name) => {
            let cfg = crate::fake::FakeConfig::scenario(name).ok_or_else(|| {
                Error::InvalidArgument(format!(
                    "There is no fake scenario called {name:?}. Known: {}.",
                    crate::fake::SCENARIOS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
                ))
            })?;
            Ok(Arc::new(crate::fake::FakeBackend::new(cfg)))
        }
        BackendChoice::Helper { exe, args } => Ok(Arc::new(crate::protocol::HelperBackend::spawn(exe, args)?)),
    }
}

/// The real implementation for this platform, in this process. Never fails: where calls cannot
/// work, the returned backend says why in its environment and in every error.
pub fn open_system() -> Arc<dyn PhoneLineBackend> {
    #[cfg(windows)]
    {
        crate::win::open()
    }
    #[cfg(not(windows))]
    {
        Arc::new(UnsupportedBackend::for_this_platform())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_environment_variable() {
        assert_eq!(BackendChoice::parse(""), Some(BackendChoice::System));
        assert_eq!(BackendChoice::parse("System"), Some(BackendChoice::System));
        assert_eq!(BackendChoice::parse("fake"), Some(BackendChoice::Fake("default".into())));
        assert_eq!(BackendChoice::parse("fake:"), Some(BackendChoice::Fake("default".into())));
        assert_eq!(BackendChoice::parse("fake:two-phones"), Some(BackendChoice::Fake("two-phones".into())));
        assert_eq!(
            BackendChoice::parse("helper:C:\\x\\host.exe"),
            Some(BackendChoice::Helper { exe: PathBuf::from("C:\\x\\host.exe"), args: vec![] })
        );
        assert_eq!(BackendChoice::parse("helper:"), None);
        assert_eq!(BackendChoice::parse("bogus"), None);
    }

    #[test]
    fn hub_drops_dead_subscribers() {
        let hub = EventHub::new();
        let a = hub.subscribe();
        let b = hub.subscribe();
        drop(b);
        hub.emit(PhoneLineEvent::PhoneRemoved { phone_id: "x".into() });
        assert_eq!(hub.subscriber_count(), 1);
        assert!(matches!(a.try_recv(), Ok(PhoneLineEvent::PhoneRemoved { .. })));
    }

    #[test]
    fn unsupported_backend_explains_itself() {
        let b = UnsupportedBackend::for_this_platform();
        assert!(b.list_phones().unwrap().is_empty());
        let e = b.register("x").unwrap_err();
        assert_eq!(e.kind(), "unsupported");
        assert!(e.to_string().contains("not available"));
        assert_eq!(b.environment().capabilities, Capabilities::none());
    }

    #[test]
    fn unknown_fake_scenario_is_a_clear_error() {
        let e = open(&BackendChoice::Fake("nope".into())).err().unwrap();
        assert_eq!(e.kind(), "invalid_argument");
        assert!(e.to_string().contains("default"));
    }
}
