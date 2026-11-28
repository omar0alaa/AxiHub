//! The Windows implementation: `Windows.ApplicationModel.Calls` (`PhoneLineTransportDevice`,
//! `PhoneLine`, `PhoneCall`) through the `windows` crate.
//!
//! All WinRT work happens on one dedicated thread that joins the multithreaded apartment (MTA)
//! and owns every WinRT object. Public methods post a job to it and wait for the answer, so
//! they can be called from any thread, including an STA UI thread, without blocking an
//! apartment on `.join()`. WinRT events arrive on pool threads and only post jobs back.
//!
//! What the S5 spike established and this code relies on:
//! * Access is kept per `PhoneLineTransportDevice` object (BTAGService starts each object as
//!   `DeniedBySystem`). Every register, unregister and connect calls `RequestAccessAsync()` on
//!   the same object first, and the worker keeps one object per phone for its whole life.
//! * Without package identity `RequestAccessAsync()` returns `DeniedBySystem`; with identity,
//!   `DeniedBySystem` means another package holds the phone or the privacy setting is off.
//! * A registration persists across processes until `UnregisterApp()` or package removal.
//! * `GetDefaultLineAsync()` fails with `ERROR_INVALID_STATE` when there is no line, and
//!   `PhoneCallManager.CallStateChanged` fires once as soon as a handler is attached.

mod env;
mod worker;

use crate::backend::{EventHub, PhoneLineBackend, Subscription, UnsupportedBackend};
use crate::error::{Error, Result};
use crate::model::*;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::Duration;
use worker::Worker;

/// What the Windows implementation finds about the system (identity, build, API version).
pub fn probe_environment() -> Environment {
    env::probe()
}

/// The oldest API version this implementation accepts: `PhoneCall` (answer, end, audio
/// routing), `PhoneLine.DialWithResultAsync`, `GetAllActivePhoneCallsAsync` and
/// `PhoneLineTransportDevice.AudioRoutingStatus` arrived in CallsPhoneContract 6 (build 20348,
/// so Windows 11 in practice). Version 5 (Windows 10 1903+) has only the transport device.
pub const MIN_CALLS_CONTRACT: u16 = 6;

type Job = Box<dyn FnOnce(&mut Worker) + Send>;

/// Open the Windows implementation, or an [`UnsupportedBackend`] that explains why not.
pub fn open() -> Arc<dyn PhoneLineBackend> {
    let env = env::probe();
    if env.calls_contract.unwrap_or(0) < MIN_CALLS_CONTRACT {
        return Arc::new(UnsupportedBackend::new(env));
    }
    match WindowsBackend::start(env.clone()) {
        Ok(b) => Arc::new(b),
        Err(e) => Arc::new(UnsupportedBackend::new(Environment { problem: Some(e.to_string()), ..env })),
    }
}

pub struct WindowsBackend {
    tx: Sender<Job>,
    hub: Arc<EventHub>,
    env: Environment,
}

/// How long one operation may take before the caller gets a timeout. Generous: connecting can
/// take seconds when the phone is slow to answer.
const OP_TIMEOUT: Duration = Duration::from_secs(45);

impl WindowsBackend {
    /// Start the worker thread, wait for the first enumeration of phones and lines.
    pub fn start(env: Environment) -> Result<WindowsBackend> {
        let hub = Arc::new(EventHub::new());
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<()>(1);
        let worker_tx = tx.clone();
        let worker_hub = hub.clone();
        let identity = env.identity.is_some();
        std::thread::Builder::new()
            .name("axihub-phoneline-winrt".into())
            .spawn(move || {
                // Join the MTA for this thread's life. S_FALSE (already initialised) is fine.
                let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
                let mut w = Worker::new(worker_hub, worker_tx, identity);
                w.start(ready_tx);
                while let Ok(job) = rx.recv() {
                    job(&mut w);
                    if w.shutdown {
                        break;
                    }
                }
                w.teardown();
            })
            .map_err(|e| Error::Platform(format!("Could not start the phone-line thread: {e}")))?;
        // The first enumeration normally takes well under a second.
        let _ = ready_rx.recv_timeout(Duration::from_secs(10));
        Ok(WindowsBackend { tx, hub, env })
    }

    fn run<T: Send + 'static>(&self, f: impl FnOnce(&mut Worker) -> Result<T> + Send + 'static) -> Result<T> {
        let (rtx, rrx) = mpsc::sync_channel(1);
        self.tx
            .send(Box::new(move |w: &mut Worker| {
                let _ = rtx.send(f(w));
            }))
            .map_err(|_| Error::Platform("The phone-line thread has stopped. Restart AxiHub's calls helper.".into()))?;
        rrx.recv_timeout(OP_TIMEOUT)
            .map_err(|_| Error::Timeout(format!("Windows did not finish the phone-line operation within {} s.", OP_TIMEOUT.as_secs())))?
    }
}

impl Drop for WindowsBackend {
    fn drop(&mut self) {
        // WinRT event handlers hold clones of `tx`, so the channel never closes on its own.
        let _ = self.tx.send(Box::new(|w: &mut Worker| w.shutdown = true));
    }
}

impl PhoneLineBackend for WindowsBackend {
    fn environment(&self) -> Environment {
        self.env.clone()
    }
    fn list_phones(&self) -> Result<Vec<PhoneStatus>> {
        self.run(|w| Ok(w.list()))
    }
    fn status(&self, phone: &str) -> Result<PhoneStatus> {
        let p = phone.to_string();
        self.run(move |w| w.status(&p))
    }
    fn request_access(&self, phone: &str) -> Result<PhoneStatus> {
        let p = phone.to_string();
        self.run(move |w| w.request_access(&p))
    }
    fn register(&self, phone: &str) -> Result<PhoneStatus> {
        let p = phone.to_string();
        self.run(move |w| w.register(&p))
    }
    fn unregister(&self, phone: &str) -> Result<PhoneStatus> {
        let p = phone.to_string();
        self.run(move |w| w.unregister(&p))
    }
    fn connect(&self, phone: &str) -> Result<PhoneStatus> {
        let p = phone.to_string();
        self.run(move |w| w.connect(&p))
    }
    fn disconnect(&self, phone: &str) -> Result<PhoneStatus> {
        let p = phone.to_string();
        self.run(move |w| {
            w.status(&p)?;
            Err(Error::NotSupported(crate::DISCONNECT_NOT_SUPPORTED.into()))
        })
    }
    fn calls(&self, phone: &str) -> Result<Vec<LineCall>> {
        let p = phone.to_string();
        self.run(move |w| w.calls(&p))
    }
    fn answer(&self, phone: &str, call: Option<&str>, audio: Option<AudioTarget>) -> Result<LineCall> {
        let (p, c) = (phone.to_string(), call.map(str::to_string));
        self.run(move |w| w.answer(&p, c.as_deref(), audio))
    }
    fn reject(&self, phone: &str, call: Option<&str>) -> Result<()> {
        let (p, c) = (phone.to_string(), call.map(str::to_string));
        self.run(move |w| w.reject(&p, c.as_deref()))
    }
    fn hang_up(&self, phone: &str, call: Option<&str>) -> Result<()> {
        let (p, c) = (phone.to_string(), call.map(str::to_string));
        self.run(move |w| w.hang_up(&p, c.as_deref()))
    }
    fn dial(&self, phone: &str, number: &str, audio: Option<AudioTarget>) -> Result<Option<LineCall>> {
        let number = normalize_number(number).map_err(Error::InvalidArgument)?;
        let p = phone.to_string();
        self.run(move |w| w.dial(&p, &number, audio))
    }
    fn route_audio(&self, phone: &str, call: Option<&str>, to: AudioTarget) -> Result<LineCall> {
        let (p, c) = (phone.to_string(), call.map(str::to_string));
        self.run(move |w| w.route_audio(&p, c.as_deref(), to))
    }
    fn set_muted(&self, phone: &str, call: Option<&str>, muted: bool) -> Result<LineCall> {
        let (p, c) = (phone.to_string(), call.map(str::to_string));
        self.run(move |w| w.set_muted(&p, c.as_deref(), muted))
    }
    fn subscribe(&self) -> Subscription {
        self.hub.subscribe()
    }
}

/// An HRESULT in words: `0x80070005 E_ACCESSDENIED: Access is denied.`
pub(crate) fn hr_text(e: &windows_core::Error) -> String {
    let code = e.code().0 as u32;
    if code == 0 {
        // windows-rs reports a null object returned with S_OK as an error with code 0.
        return "Windows returned no object".into();
    }
    let name = match code {
        0x80004005 => " E_FAIL",
        0x8000000E => " E_ILLEGAL_METHOD_CALL",
        0x80040154 => " REGDB_E_CLASSNOTREG",
        0x8001010E => " RPC_E_WRONG_THREAD",
        0x80070005 => " E_ACCESSDENIED",
        0x80070057 => " E_INVALIDARG",
        0x80070490 => " E_ELEMENT_NOT_FOUND",
        0x8007048F => " ERROR_DEVICE_NOT_CONNECTED",
        0x800705B4 => " ERROR_TIMEOUT",
        0x800706BA => " RPC_S_SERVER_UNAVAILABLE",
        0x8007139F => " ERROR_INVALID_STATE",
        _ => "",
    };
    let msg = e.message();
    let msg = msg.trim();
    if msg.is_empty() { format!("0x{code:08X}{name}") } else { format!("0x{code:08X}{name}: {msg}") }
}

/// A failed WinRT call as an [`Error`]. `E_ACCESSDENIED` becomes `AccessDenied`, because on
/// this API it means "access was not granted on this object".
pub(crate) fn winrt_err(what: &str, e: &windows_core::Error) -> Error {
    if e.code().0 as u32 == 0x80070005 {
        return Error::AccessDenied(format!(
            "Windows denied {what} (E_ACCESSDENIED). AxiHub does not have access to this phone: another app may be taking its calls, or phone-call access is off in Settings > Privacy & security > Phone calls."
        ));
    }
    Error::Platform(format!("{what} failed: {}", hr_text(e)))
}
