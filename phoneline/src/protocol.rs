//! The helper-process protocol: JSON, one message per line, over the helper's stdin and stdout.
//!
//! The desktop app does not get package identity; `axihub-phoneline-host.exe` does (through the
//! identity package), so the app starts that helper and talks to it. [`HelperBackend`] is the
//! app's side and implements [`PhoneLineBackend`], so the app uses the helper exactly like an
//! in-process backend. [`serve`] is the helper's side.
//!
//! ```text
//! helper -> app   {"type":"hello","protocol":1,"environment":{...}}           once, first
//! app -> helper   {"id":7,"op":"answer","phone":"...","call":null,"audio":"pc"}
//! helper -> app   {"type":"response","id":7,"ok":{...}}                      or
//!                 {"type":"response","id":7,"error":{"kind":"no_call","message":"..."}}
//! helper -> app   {"type":"event","event":{"event":"calls_changed",...}}     any time
//! ```
//!
//! The helper stops when its stdin closes, which happens when the app exits for any reason.

use crate::backend::{EventHub, PhoneLineBackend, Subscription};
use crate::error::{Error, Result};
use crate::model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const PROTOCOL_VERSION: u32 = 1;

/// One request from the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Environment,
    ListPhones,
    Status { phone: String },
    RequestAccess { phone: String },
    Register { phone: String },
    Unregister { phone: String },
    Connect { phone: String },
    Disconnect { phone: String },
    Calls { phone: String },
    Answer { phone: String, call: Option<String>, audio: Option<AudioTarget> },
    Reject { phone: String, call: Option<String> },
    HangUp { phone: String, call: Option<String> },
    Dial { phone: String, number: String, audio: Option<AudioTarget> },
    RouteAudio { phone: String, call: Option<String>, to: AudioTarget },
    SetMuted { phone: String, call: Option<String>, muted: bool },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestEnvelope {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

/// One message from the helper.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMessage {
    Hello {
        protocol: u32,
        environment: Environment,
    },
    Response {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ok: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<Error>,
    },
    Event {
        event: PhoneLineEvent,
    },
}

fn to_value<T: Serialize>(r: Result<T>) -> std::result::Result<Value, Error> {
    r.and_then(|v| serde_json::to_value(v).map_err(|e| Error::Helper(format!("Could not encode the answer: {e}"))))
}

/// Carry one request out on the backend.
pub fn handle(backend: &dyn PhoneLineBackend, req: Request) -> std::result::Result<Value, Error> {
    match req {
        Request::Environment => to_value(Ok(backend.environment())),
        Request::ListPhones => to_value(backend.list_phones()),
        Request::Status { phone } => to_value(backend.status(&phone)),
        Request::RequestAccess { phone } => to_value(backend.request_access(&phone)),
        Request::Register { phone } => to_value(backend.register(&phone)),
        Request::Unregister { phone } => to_value(backend.unregister(&phone)),
        Request::Connect { phone } => to_value(backend.connect(&phone)),
        Request::Disconnect { phone } => to_value(backend.disconnect(&phone)),
        Request::Calls { phone } => to_value(backend.calls(&phone)),
        Request::Answer { phone, call, audio } => to_value(backend.answer(&phone, call.as_deref(), audio)),
        Request::Reject { phone, call } => to_value(backend.reject(&phone, call.as_deref())),
        Request::HangUp { phone, call } => to_value(backend.hang_up(&phone, call.as_deref())),
        Request::Dial { phone, number, audio } => to_value(backend.dial(&phone, &number, audio)),
        Request::RouteAudio { phone, call, to } => to_value(backend.route_audio(&phone, call.as_deref(), to)),
        Request::SetMuted { phone, call, muted } => to_value(backend.set_muted(&phone, call.as_deref(), muted)),
    }
}

fn write_line<W: Write>(out: &Mutex<W>, msg: &HostMessage) -> std::io::Result<()> {
    let mut line = serde_json::to_string(msg).map_err(std::io::Error::other)?;
    line.push('\n');
    let mut w = out.lock().unwrap_or_else(|e| e.into_inner());
    w.write_all(line.as_bytes())?;
    w.flush()
}

/// The helper's side: say hello, forward every event, answer requests until `input` ends.
/// Requests are answered in order, one at a time.
pub fn serve<R: BufRead, W: Write + Send + 'static>(backend: Arc<dyn PhoneLineBackend>, input: R, output: W) -> std::io::Result<()> {
    let out = Arc::new(Mutex::new(output));
    let events = backend.subscribe();
    write_line(&out, &HostMessage::Hello { protocol: PROTOCOL_VERSION, environment: backend.environment() })?;
    let stop = Arc::new(AtomicBool::new(false));
    let forwarder = {
        let out = out.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match events.recv_timeout(Duration::from_millis(200)) {
                    Ok(event) => {
                        if write_line(&out, &HostMessage::Event { event }).is_err() {
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
    };
    let mut result = Ok(());
    for line in input.lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                result = Err(e);
                break;
            }
        };
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        let msg = match serde_json::from_str::<RequestEnvelope>(line) {
            Ok(env) => match handle(backend.as_ref(), env.request) {
                Ok(v) => HostMessage::Response { id: env.id, ok: Some(v), error: None },
                Err(e) => HostMessage::Response { id: env.id, ok: None, error: Some(e) },
            },
            Err(e) => {
                // Answer what can be answered: a request with an id but an unknown op.
                let id = serde_json::from_str::<Value>(line).ok().and_then(|v| v.get("id").and_then(Value::as_u64)).unwrap_or(0);
                HostMessage::Response { id, ok: None, error: Some(Error::Helper(format!("The calls helper did not understand a request: {e}"))) }
            }
        };
        if let Err(e) = write_line(&out, &msg) {
            result = Err(e);
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = forwarder.join();
    result
}

// ---------------------------------------------------------------- the app's side

type Pending = Mutex<HashMap<u64, SyncSender<std::result::Result<Value, Error>>>>;

struct Inner {
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    pending: Pending,
    next: AtomicU64,
    hub: EventHub,
    env: Mutex<Environment>,
    alive: AtomicBool,
    child: Mutex<Option<Child>>,
}

/// A backend in a helper process. Cheap to share; dropping the last handle closes the helper's
/// stdin, which makes it exit.
pub struct HelperBackend {
    inner: Arc<Inner>,
    timeout: Duration,
}

/// The generous default per-request timeout (connecting and dialling can take seconds).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

impl HelperBackend {
    /// Start the helper exe with `args` and wait for its hello.
    pub fn spawn(exe: &Path, args: &[String]) -> Result<HelperBackend> {
        let mut cmd = Command::new(exe);
        cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| Error::Helper(format!("Could not start AxiHub's calls helper ({}): {e}", exe.display())))?;
        let stdin = child.stdin.take().ok_or_else(|| Error::Helper("The calls helper has no input pipe.".into()))?;
        let stdout = child.stdout.take().ok_or_else(|| Error::Helper("The calls helper has no output pipe.".into()))?;
        let b = Self::connect(BufReader::new(stdout), stdin)?;
        *b.inner.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        Ok(b)
    }

    /// Talk to a helper over any pair of streams (tests use in-process pipes).
    pub fn connect<R: BufRead + Send + 'static, W: Write + Send + 'static>(reader: R, writer: W) -> Result<HelperBackend> {
        let (hello_tx, hello_rx) = mpsc::sync_channel::<std::result::Result<Environment, String>>(1);
        let inner = Arc::new(Inner {
            writer: Mutex::new(Some(Box::new(writer))),
            pending: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            hub: EventHub::new(),
            env: Mutex::new(placeholder_env()),
            alive: AtomicBool::new(true),
            child: Mutex::new(None),
        });
        let reader_inner = inner.clone();
        std::thread::Builder::new()
            .name("axihub-phoneline-helper-reader".into())
            .spawn(move || read_loop(reader_inner, reader, hello_tx))
            .map_err(|e| Error::Helper(format!("Could not start the helper reader thread: {e}")))?;
        match hello_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(env)) => {
                *inner.env.lock().unwrap_or_else(|e| e.into_inner()) = env;
                Ok(HelperBackend { inner, timeout: REQUEST_TIMEOUT })
            }
            Ok(Err(e)) => Err(Error::Helper(e)),
            Err(_) => Err(Error::Helper("AxiHub's calls helper did not answer within 15 s.".into())),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Whether the helper is still running and answering.
    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    fn call<T: for<'de> Deserialize<'de>>(&self, request: Request) -> Result<T> {
        if !self.is_alive() {
            return Err(Error::Helper(HELPER_GONE.into()));
        }
        let id = self.inner.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::sync_channel(1);
        self.inner.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        let mut line = serde_json::to_string(&RequestEnvelope { id, request }).map_err(|e| Error::Helper(e.to_string()))?;
        line.push('\n');
        let sent = {
            let mut w = self.inner.writer.lock().unwrap_or_else(|e| e.into_inner());
            match w.as_mut() {
                Some(w) => w.write_all(line.as_bytes()).and_then(|_| w.flush()).is_ok(),
                None => false,
            }
        };
        if !sent {
            self.inner.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            return Err(Error::Helper(HELPER_GONE.into()));
        }
        let r = rx.recv_timeout(self.timeout);
        self.inner.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        match r {
            Ok(Ok(v)) => serde_json::from_value(v).map_err(|e| Error::Helper(format!("The calls helper sent an answer this version cannot read: {e}"))),
            Ok(Err(e)) => Err(e),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(Error::Timeout(format!("AxiHub's calls helper did not answer within {} s.", self.timeout.as_secs()))),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(Error::Helper(HELPER_GONE.into())),
        }
    }
}

const HELPER_GONE: &str = "AxiHub's calls helper has stopped. Restart it (turn calls off and on again).";

fn placeholder_env() -> Environment {
    Environment {
        backend: BackendKind::Helper,
        platform: std::env::consts::OS.to_string(),
        os_version: None,
        os_build: None,
        calls_contract: None,
        identity: None,
        developer_mode: None,
        phone_calls_consent: None,
        capabilities: Capabilities::none(),
        problem: Some("The calls helper has not reported yet.".into()),
    }
}

fn read_loop<R: BufRead>(inner: Arc<Inner>, reader: R, hello: SyncSender<std::result::Result<Environment, String>>) {
    let mut greeted = false;
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg = match serde_json::from_str::<HostMessage>(line) {
            Ok(m) => m,
            Err(_) if !greeted => {
                let _ = hello.try_send(Err(format!("AxiHub's calls helper sent something unexpected instead of its greeting: {}", line.chars().take(120).collect::<String>())));
                break;
            }
            Err(_) => continue,
        };
        match msg {
            HostMessage::Hello { protocol, environment } => {
                greeted = true;
                if protocol != PROTOCOL_VERSION {
                    let _ = hello.try_send(Err(format!(
                        "AxiHub's calls helper speaks protocol {protocol}, this app speaks {PROTOCOL_VERSION}. Reinstall AxiHub so both match."
                    )));
                    break;
                }
                let _ = hello.try_send(Ok(environment));
            }
            HostMessage::Response { id, ok, error } => {
                let tx = inner.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                if let Some(tx) = tx {
                    let r = match error {
                        Some(e) => Err(e),
                        None => Ok(ok.unwrap_or(Value::Null)),
                    };
                    let _ = tx.try_send(r);
                }
            }
            HostMessage::Event { event } => inner.hub.emit(event),
        }
    }
    inner.alive.store(false, Ordering::SeqCst);
    if !greeted {
        let _ = hello.try_send(Err("AxiHub's calls helper exited before it was ready.".into()));
    }
    for (_, tx) in inner.pending.lock().unwrap_or_else(|e| e.into_inner()).drain() {
        let _ = tx.try_send(Err(Error::Helper(HELPER_GONE.into())));
    }
    inner.hub.emit(PhoneLineEvent::BackendLost { message: HELPER_GONE.into() });
}

impl Drop for HelperBackend {
    fn drop(&mut self) {
        // Closing stdin ends the helper's request loop; give it a moment, then make sure.
        self.inner.writer.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = self.inner.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            for _ in 0..20 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl PhoneLineBackend for HelperBackend {
    fn environment(&self) -> Environment {
        let mut env = self.inner.env.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !self.is_alive() {
            env.capabilities = Capabilities::none();
            env.problem = Some(HELPER_GONE.into());
        }
        env
    }
    fn list_phones(&self) -> Result<Vec<PhoneStatus>> {
        self.call(Request::ListPhones)
    }
    fn status(&self, phone: &str) -> Result<PhoneStatus> {
        self.call(Request::Status { phone: phone.into() })
    }
    fn request_access(&self, phone: &str) -> Result<PhoneStatus> {
        self.call(Request::RequestAccess { phone: phone.into() })
    }
    fn register(&self, phone: &str) -> Result<PhoneStatus> {
        self.call(Request::Register { phone: phone.into() })
    }
    fn unregister(&self, phone: &str) -> Result<PhoneStatus> {
        self.call(Request::Unregister { phone: phone.into() })
    }
    fn connect(&self, phone: &str) -> Result<PhoneStatus> {
        self.call(Request::Connect { phone: phone.into() })
    }
    fn disconnect(&self, phone: &str) -> Result<PhoneStatus> {
        self.call(Request::Disconnect { phone: phone.into() })
    }
    fn calls(&self, phone: &str) -> Result<Vec<LineCall>> {
        self.call(Request::Calls { phone: phone.into() })
    }
    fn answer(&self, phone: &str, call: Option<&str>, audio: Option<AudioTarget>) -> Result<LineCall> {
        self.call(Request::Answer { phone: phone.into(), call: call.map(Into::into), audio })
    }
    fn reject(&self, phone: &str, call: Option<&str>) -> Result<()> {
        self.call(Request::Reject { phone: phone.into(), call: call.map(Into::into) })
    }
    fn hang_up(&self, phone: &str, call: Option<&str>) -> Result<()> {
        self.call(Request::HangUp { phone: phone.into(), call: call.map(Into::into) })
    }
    fn dial(&self, phone: &str, number: &str, audio: Option<AudioTarget>) -> Result<Option<LineCall>> {
        self.call(Request::Dial { phone: phone.into(), number: number.into(), audio })
    }
    fn route_audio(&self, phone: &str, call: Option<&str>, to: AudioTarget) -> Result<LineCall> {
        self.call(Request::RouteAudio { phone: phone.into(), call: call.map(Into::into), to })
    }
    fn set_muted(&self, phone: &str, call: Option<&str>, muted: bool) -> Result<LineCall> {
        self.call(Request::SetMuted { phone: phone.into(), call: call.map(Into::into), muted })
    }
    fn subscribe(&self) -> Subscription {
        self.inner.hub.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_format() {
        let r = RequestEnvelope { id: 7, request: Request::Answer { phone: "p".into(), call: None, audio: Some(AudioTarget::Pc) } };
        let j = serde_json::to_string(&r).unwrap();
        assert_eq!(j, r#"{"id":7,"op":"answer","phone":"p","call":null,"audio":"pc"}"#);
        let back: RequestEnvelope = serde_json::from_str(&j).unwrap();
        assert_eq!(back.request, r.request);
        let lp: RequestEnvelope = serde_json::from_str(r#"{"id":1,"op":"list_phones"}"#).unwrap();
        assert_eq!(lp.request, Request::ListPhones);
    }

    #[test]
    fn response_wire_format() {
        let ok = HostMessage::Response { id: 3, ok: Some(Value::Null), error: None };
        assert_eq!(serde_json::to_string(&ok).unwrap(), r#"{"type":"response","id":3,"ok":null}"#);
        let err = HostMessage::Response { id: 4, ok: None, error: Some(Error::NoCall("none".into())) };
        assert_eq!(serde_json::to_string(&err).unwrap(), r#"{"type":"response","id":4,"error":{"kind":"no_call","message":"none"}}"#);
    }
}
