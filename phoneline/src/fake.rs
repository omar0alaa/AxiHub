//! A scripted stand-in for the phone line, so the desktop app, its tests and the CLI run with
//! no phone and no Bluetooth. It follows the rules the Windows implementation follows (access
//! before register, register before connect, one owner per phone, no disconnect by default),
//! and adds controls for what only the phone or the network can do in reality: a call
//! coming in, the other party answering or hanging up, the Bluetooth link dropping, another app
//! taking the phone, and one-shot failures.

use crate::backend::{EventHub, PhoneLineBackend, Subscription};
use crate::error::{Error, Result};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// One scripted phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FakePhone {
    pub id: String,
    pub name: String,
    pub address: String,
    /// Another app that already takes this phone's calls (access is then denied).
    pub holder: Option<String>,
    pub registered: bool,
    pub connected: bool,
    pub in_band_ringing: bool,
    /// Whether the phone lets the computer take call audio.
    pub can_route: bool,
}

impl FakePhone {
    pub fn pixel() -> Self {
        FakePhone {
            id: "fake:pixel".into(),
            name: "Pixel phone".into(),
            address: "AA:BB:CC:00:11:22".into(),
            holder: None,
            registered: false,
            connected: false,
            in_band_ringing: true,
            can_route: true,
        }
    }

    pub fn work() -> Self {
        FakePhone { id: "fake:work".into(), name: "Work phone".into(), address: "AA:BB:CC:00:11:33".into(), ..FakePhone::pixel() }
    }
}

/// How the fake starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeConfig {
    /// Whether the process "has package identity".
    pub identity: bool,
    /// Whether the system "has the phone-line API".
    pub supported: bool,
    pub phones: Vec<FakePhone>,
    /// How long `connect` takes (it reports `connecting` first).
    pub connect_delay: Duration,
    /// Whether `disconnect` works (Windows: no; a future Linux implementation: yes).
    pub can_disconnect: bool,
}

impl Default for FakeConfig {
    fn default() -> Self {
        FakeConfig {
            identity: true,
            supported: true,
            phones: vec![FakePhone::pixel()],
            connect_delay: Duration::from_millis(150),
            can_disconnect: false,
        }
    }
}

/// The named scenarios, with what each one sets up.
pub const SCENARIOS: &[(&str, &str)] = &[
    ("default", "one phone, identity present, access allowed, not registered yet"),
    ("ready", "one phone, already registered and connected"),
    ("two-phones", "two phones, neither registered"),
    ("no-identity", "one phone, but the process has no package identity"),
    ("held-by-other-app", "one phone whose calls another app (Phone Link) already takes"),
    ("unsupported", "a system without the phone-line API"),
    ("no-phones", "identity present, no phone paired"),
    ("no-audio-routing", "one connected phone that will not let the computer take call audio"),
    ("linux-like", "like default, but disconnect works (as a PipeWire implementation would)"),
];

impl FakeConfig {
    pub fn scenario(name: &str) -> Option<FakeConfig> {
        let d = FakeConfig::default();
        Some(match name {
            "default" => d,
            "ready" => FakeConfig { phones: vec![FakePhone { registered: true, connected: true, ..FakePhone::pixel() }], ..d },
            "two-phones" => FakeConfig { phones: vec![FakePhone::pixel(), FakePhone::work()], ..d },
            "no-identity" => FakeConfig { identity: false, ..d },
            "held-by-other-app" | "denied" => {
                FakeConfig { phones: vec![FakePhone { holder: Some("Phone Link".into()), ..FakePhone::pixel() }], ..d }
            }
            "unsupported" => FakeConfig { supported: false, ..d },
            "no-phones" => FakeConfig { phones: vec![], ..d },
            "no-audio-routing" => FakeConfig {
                phones: vec![FakePhone { registered: true, connected: true, can_route: false, ..FakePhone::pixel() }],
                ..d
            },
            "linux-like" => FakeConfig { can_disconnect: true, ..d },
            _ => return None,
        })
    }
}

/// Operations that [`FakeBackend::fail_next`] can make fail once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FakeOp {
    Access,
    Register,
    Unregister,
    Connect,
    Answer,
    Reject,
    HangUp,
    Dial,
    Route,
    Mute,
}

impl std::str::FromStr for FakeOp {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        Ok(match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "access" => FakeOp::Access,
            "register" => FakeOp::Register,
            "unregister" => FakeOp::Unregister,
            "connect" => FakeOp::Connect,
            "answer" => FakeOp::Answer,
            "reject" => FakeOp::Reject,
            "hang_up" | "hangup" => FakeOp::HangUp,
            "dial" => FakeOp::Dial,
            "route" => FakeOp::Route,
            "mute" => FakeOp::Mute,
            other => return Err(format!("unknown operation {other:?}")),
        })
    }
}

struct PhoneSim {
    cfg: FakePhone,
    access: Option<AccessStatus>,
    connecting: bool,
    line_id: Option<String>,
    calls: Vec<LineCall>,
    last_error: Option<String>,
    /// Set by `set_fault`: the phone's state cannot be read.
    fault: Option<String>,
}

struct State {
    identity: bool,
    supported: bool,
    can_disconnect: bool,
    connect_delay: Duration,
    phones: Vec<PhoneSim>,
    failures: HashMap<FakeOp, String>,
    next_call: u64,
    next_line: u64,
}

pub struct FakeBackend {
    state: Mutex<State>,
    hub: EventHub,
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl State {
    fn idx(&self, phone: &str) -> Result<usize> {
        self.phones
            .iter()
            .position(|p| p.cfg.id.eq_ignore_ascii_case(phone))
            .ok_or_else(|| Error::PhoneNotFound(format!("No paired phone has the id {phone:?}. It may have been removed from Bluetooth settings.")))
    }

    fn snapshot(&self, i: usize) -> PhoneStatus {
        let p = &self.phones[i];
        let state = if !self.supported {
            PhoneState::Unsupported
        } else if !self.identity {
            PhoneState::NoIdentity
        } else if p.fault.is_some() {
            PhoneState::Error
        } else if matches!(p.access, Some(AccessStatus::DeniedBySystem | AccessStatus::DeniedByUser)) {
            PhoneState::AccessDenied
        } else if !p.cfg.registered {
            PhoneState::NotRegistered
        } else if p.connecting {
            PhoneState::Connecting
        } else if p.cfg.connected {
            PhoneState::Connected
        } else {
            PhoneState::Registered
        };
        let other = match state {
            PhoneState::Unsupported => Some(UNSUPPORTED),
            PhoneState::Error => p.fault.as_deref(),
            _ => None,
        };
        PhoneStatus {
            id: p.cfg.id.clone(),
            name: p.cfg.name.clone(),
            address: format_bt_address(&p.cfg.address),
            state,
            detail: state_detail(state, p.access, other),
            registered: Some(p.cfg.registered),
            connected: Some(p.cfg.connected),
            access: p.access,
            audio_routing: Some(if p.cfg.can_route { AudioRoutingStatus::CanRouteToPc } else { AudioRoutingStatus::CannotRouteToPc }),
            in_band_ringing: Some(p.cfg.in_band_ringing),
            line: p.line_id.as_ref().map(|id| LineInfo { id: id.clone(), name: p.cfg.name.clone(), can_dial: true, network_name: None }),
            last_error: p.last_error.clone(),
        }
    }

    /// The checks every phone operation shares.
    fn usable(&self, phone: &str) -> Result<usize> {
        if !self.supported {
            return Err(Error::Unsupported(UNSUPPORTED.into()));
        }
        if !self.identity {
            return Err(Error::no_identity());
        }
        let i = self.idx(phone)?;
        if let Some(f) = &self.phones[i].fault {
            return Err(Error::Platform(f.clone()));
        }
        Ok(i)
    }

    fn take_failure(&mut self, op: FakeOp, i: usize) -> Result<()> {
        if let Some(msg) = self.failures.remove(&op) {
            self.phones[i].last_error = Some(msg.clone());
            return Err(Error::Platform(msg));
        }
        Ok(())
    }

    fn connected(&self, i: usize) -> Result<()> {
        let p = &self.phones[i];
        if !p.cfg.registered {
            return Err(Error::NotRegistered(format!("AxiHub is not registered for {}. Register it first.", p.cfg.name)));
        }
        if !p.cfg.connected {
            return Err(Error::NotConnected(format!("The hands-free link to {} is not connected. Connect it first.", p.cfg.name)));
        }
        Ok(())
    }

    fn access(&mut self, i: usize) -> Result<()> {
        let p = &mut self.phones[i];
        if p.cfg.holder.is_some() {
            p.access = Some(AccessStatus::DeniedBySystem);
            return Err(Error::AccessDenied(DENIED_BY_SYSTEM.into()));
        }
        p.access = Some(AccessStatus::Allowed);
        Ok(())
    }

    /// Find the call an operation means: by id, or the first whose status is in `want`.
    fn pick(&self, i: usize, call: Option<&str>, want: &[CallStatus], none: &str) -> Result<usize> {
        let calls = &self.phones[i].calls;
        if let Some(id) = call {
            return calls
                .iter()
                .position(|c| c.id == id && c.status.is_live())
                .ok_or_else(|| Error::NoCall(format!("There is no call {id:?} in progress on {}.", self.phones[i].cfg.name)));
        }
        for w in want {
            if let Some(n) = calls.iter().position(|c| c.status == *w) {
                return Ok(n);
            }
        }
        Err(Error::NoCall(format!("{none} on {}.", self.phones[i].cfg.name)))
    }

    fn new_call(&mut self, i: usize, status: CallStatus, direction: CallDirection, number: Option<String>, name: Option<String>, audio: AudioRoute) -> LineCall {
        self.next_call += 1;
        LineCall {
            id: format!("fake-call-{}", self.next_call),
            phone_id: self.phones[i].cfg.id.clone(),
            status,
            direction,
            number,
            name,
            audio,
            muted: false,
            hold_supported: Some(true),
            started_at: Some(now_ms()),
        }
    }
}

const UNSUPPORTED: &str = "This system has no phone-line API (fake scenario \"unsupported\"). Calls through the computer need Windows 11.";

impl FakeBackend {
    pub fn new(cfg: FakeConfig) -> Self {
        let mut next_line = 0;
        let phones = cfg
            .phones
            .into_iter()
            .map(|p| {
                let line_id = if p.registered && p.connected {
                    next_line += 1;
                    Some(format!("fake-line-{next_line}"))
                } else {
                    None
                };
                PhoneSim { cfg: p, access: None, connecting: false, line_id, calls: Vec::new(), last_error: None, fault: None }
            })
            .collect();
        FakeBackend {
            state: Mutex::new(State {
                identity: cfg.identity,
                supported: cfg.supported,
                can_disconnect: cfg.can_disconnect,
                connect_delay: cfg.connect_delay,
                phones,
                failures: HashMap::new(),
                next_call: 0,
                next_line,
            }),
            hub: EventHub::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit_phone(&self, st: &State, i: usize) {
        self.hub.emit(PhoneLineEvent::PhoneChanged { phone: st.snapshot(i) });
    }

    fn emit_calls(&self, st: &State, i: usize) {
        let p = &st.phones[i];
        self.hub.emit(PhoneLineEvent::CallsChanged { phone_id: p.cfg.id.clone(), calls: p.calls.clone() });
    }

    /// Report ended calls once, then drop them.
    fn sweep_ended(&self, st: &mut State, i: usize) {
        if st.phones[i].calls.iter().any(|c| !c.status.is_live()) {
            self.emit_calls(st, i);
            st.phones[i].calls.retain(|c| c.status.is_live());
            self.emit_calls(st, i);
        }
    }

    /// Run a phone operation; on failure remember the message on the phone and announce it.
    fn with_phone<T>(&self, phone: &str, f: impl FnOnce(&mut State, usize) -> Result<T>) -> Result<T> {
        let mut st = self.lock();
        let i = st.usable(phone)?;
        let before = st.snapshot(i);
        let r = f(&mut st, i);
        // "Nothing to act on", a bad argument or a missing feature is not the phone's fault.
        if let Err(e) = &r
            && !matches!(e, Error::NoCall(_) | Error::InvalidArgument(_) | Error::NotSupported(_))
        {
            st.phones[i].last_error = Some(e.to_string());
        }
        if st.snapshot(i) != before {
            self.emit_phone(&st, i);
        }
        r
    }

    // ---------------------------------------------------------------- controls

    /// A call comes in on the phone. Seen by the computer only while connected.
    pub fn ring(&self, phone: &str, number: Option<&str>, name: Option<&str>) -> Result<LineCall> {
        let mut st = self.lock();
        let i = st.usable(phone)?;
        st.connected(i)?;
        // With in-band ringing the ring tone already plays over the link, on the computer.
        let route = if st.phones[i].cfg.in_band_ringing { AudioRoute::Pc } else { AudioRoute::Unknown };
        let call = st.new_call(i, CallStatus::Incoming, CallDirection::Incoming, number.map(str::to_string), name.map(str::to_string), route);
        st.phones[i].calls.push(call.clone());
        self.emit_calls(&st, i);
        Ok(call)
    }

    /// The other party picks up an outgoing call that is still dialling.
    pub fn remote_answer(&self, phone: &str) -> Result<LineCall> {
        let mut st = self.lock();
        let i = st.usable(phone)?;
        let n = st.pick(i, None, &[CallStatus::Dialing], "There is no outgoing call waiting to be answered")?;
        st.phones[i].calls[n].status = CallStatus::Talking;
        let c = st.phones[i].calls[n].clone();
        self.emit_calls(&st, i);
        Ok(c)
    }

    /// The other party hangs up (or the caller gives up while it rings).
    pub fn remote_hang_up(&self, phone: &str) -> Result<()> {
        let mut st = self.lock();
        let i = st.usable(phone)?;
        if !st.phones[i].calls.iter().any(|c| c.status.is_live()) {
            return Err(Error::NoCall(format!("There is no call in progress on {}.", st.phones[i].cfg.name)));
        }
        for c in st.phones[i].calls.iter_mut().filter(|c| c.status.is_live()) {
            c.status = CallStatus::Ended;
        }
        self.sweep_ended(&mut st, i);
        Ok(())
    }

    /// The Bluetooth link drops (phone out of range, Bluetooth off). Calls carried by the
    /// computer are lost; the registration stays.
    pub fn drop_link(&self, phone: &str) -> Result<()> {
        let mut st = self.lock();
        let i = st.idx(phone)?;
        let p = &mut st.phones[i];
        p.cfg.connected = false;
        p.connecting = false;
        p.line_id = None;
        for c in p.calls.iter_mut() {
            c.status = CallStatus::Lost;
        }
        p.last_error = Some(format!("The Bluetooth link to {} dropped.", p.cfg.name));
        self.sweep_ended(&mut st, i);
        self.emit_phone(&st, i);
        Ok(())
    }

    /// Another app takes (Some) or releases (None) the phone's calls. Taking it also drops this
    /// app's registration, as only one app can hold a phone.
    pub fn set_holder(&self, phone: &str, holder: Option<&str>) -> Result<()> {
        let mut st = self.lock();
        let i = st.idx(phone)?;
        let p = &mut st.phones[i];
        p.cfg.holder = holder.map(str::to_string);
        if holder.is_some() {
            p.cfg.registered = false;
            p.cfg.connected = false;
            p.line_id = None;
            p.calls.clear();
            p.access = Some(AccessStatus::DeniedBySystem);
        } else if p.access == Some(AccessStatus::DeniedBySystem) {
            p.access = None;
        }
        self.emit_calls(&st, i);
        self.emit_phone(&st, i);
        Ok(())
    }

    /// Make the next `op` fail once with `message`.
    pub fn fail_next(&self, op: FakeOp, message: &str) {
        self.lock().failures.insert(op, message.to_string());
    }

    /// Put a phone in (Some) or out of (None) the `error` state.
    pub fn set_fault(&self, phone: &str, fault: Option<&str>) -> Result<()> {
        let mut st = self.lock();
        let i = st.idx(phone)?;
        st.phones[i].fault = fault.map(str::to_string);
        self.emit_phone(&st, i);
        Ok(())
    }

    /// A phone is paired.
    pub fn add_phone(&self, phone: FakePhone) {
        let mut st = self.lock();
        st.phones.retain(|p| !p.cfg.id.eq_ignore_ascii_case(&phone.id));
        st.phones.push(PhoneSim { cfg: phone, access: None, connecting: false, line_id: None, calls: vec![], last_error: None, fault: None });
        let i = st.phones.len() - 1;
        self.hub.emit(PhoneLineEvent::PhoneAdded { phone: st.snapshot(i) });
    }

    /// A phone is unpaired.
    pub fn remove_phone(&self, phone: &str) -> Result<()> {
        let mut st = self.lock();
        let i = st.idx(phone)?;
        let p = st.phones.remove(i);
        self.hub.emit(PhoneLineEvent::PhoneRemoved { phone_id: p.cfg.id });
        Ok(())
    }
}

impl PhoneLineBackend for FakeBackend {
    fn environment(&self) -> Environment {
        let st = self.lock();
        let ok = st.supported && st.identity;
        let mut caps = if ok { Capabilities::windows() } else { Capabilities::none() };
        caps.disconnect = ok && st.can_disconnect;
        Environment {
            backend: BackendKind::Fake,
            platform: "fake".into(),
            os_version: Some("fake".into()),
            os_build: None,
            calls_contract: st.supported.then_some(7),
            identity: st.identity.then(|| PackageIdentity {
                full_name: "AxiHub.PhoneLine_0.1.0.0_neutral__fake".into(),
                family_name: Some("AxiHub.PhoneLine_fake".into()),
                app_id: Some("AxiHub.PhoneLine_fake!PhoneLineHost".into()),
            }),
            developer_mode: None,
            phone_calls_consent: Some("Allow".into()),
            capabilities: caps,
            problem: if !st.supported {
                Some(UNSUPPORTED.into())
            } else if !st.identity {
                Some(crate::error::NO_IDENTITY.into())
            } else {
                None
            },
        }
    }

    fn list_phones(&self) -> Result<Vec<PhoneStatus>> {
        let st = self.lock();
        Ok((0..st.phones.len()).map(|i| st.snapshot(i)).collect())
    }

    fn status(&self, phone: &str) -> Result<PhoneStatus> {
        let st = self.lock();
        let i = st.idx(phone)?;
        Ok(st.snapshot(i))
    }

    fn request_access(&self, phone: &str) -> Result<PhoneStatus> {
        self.with_phone(phone, |st, i| {
            st.take_failure(FakeOp::Access, i)?;
            st.access(i)?;
            Ok(st.snapshot(i))
        })
    }

    fn register(&self, phone: &str) -> Result<PhoneStatus> {
        self.with_phone(phone, |st, i| {
            st.access(i)?;
            st.take_failure(FakeOp::Register, i)?;
            st.phones[i].cfg.registered = true;
            st.phones[i].last_error = None;
            Ok(st.snapshot(i))
        })
    }

    fn unregister(&self, phone: &str) -> Result<PhoneStatus> {
        let r = self.with_phone(phone, |st, i| {
            st.access(i)?;
            st.take_failure(FakeOp::Unregister, i)?;
            let p = &mut st.phones[i];
            p.cfg.registered = false;
            p.cfg.connected = false;
            p.line_id = None;
            let had_calls = !p.calls.is_empty();
            p.calls.clear();
            p.last_error = None;
            Ok((st.snapshot(i), had_calls))
        })?;
        if r.1 {
            self.hub.emit(PhoneLineEvent::CallsChanged { phone_id: r.0.id.clone(), calls: vec![] });
        }
        Ok(r.0)
    }

    fn connect(&self, phone: &str) -> Result<PhoneStatus> {
        let delay = {
            let mut st = self.lock();
            let i = st.usable(phone)?;
            if let Err(e) = st.access(i) {
                st.phones[i].last_error = Some(e.to_string());
                self.emit_phone(&st, i);
                return Err(e);
            }
            if !st.phones[i].cfg.registered {
                return Err(Error::NotRegistered(format!("AxiHub is not registered for {}. Register it first.", st.phones[i].cfg.name)));
            }
            if st.phones[i].cfg.connected {
                return Ok(st.snapshot(i));
            }
            st.phones[i].connecting = true;
            self.emit_phone(&st, i);
            st.connect_delay
        };
        // The link takes a moment, during which the phone shows `connecting`.
        std::thread::sleep(delay);
        let mut st = self.lock();
        let i = st.idx(phone)?;
        st.phones[i].connecting = false;
        if let Err(e) = st.take_failure(FakeOp::Connect, i) {
            self.emit_phone(&st, i);
            return Err(e);
        }
        if !st.phones[i].cfg.registered {
            // Unregistered (or taken by another app) while connecting.
            self.emit_phone(&st, i);
            return Err(Error::NotRegistered(format!("AxiHub stopped being registered for {} while connecting.", st.phones[i].cfg.name)));
        }
        st.next_line += 1;
        let line = format!("fake-line-{}", st.next_line);
        let p = &mut st.phones[i];
        p.cfg.connected = true;
        p.line_id = Some(line);
        p.last_error = None;
        self.emit_phone(&st, i);
        Ok(st.snapshot(i))
    }

    fn disconnect(&self, phone: &str) -> Result<PhoneStatus> {
        self.with_phone(phone, |st, i| {
            if !st.can_disconnect {
                return Err(Error::NotSupported(crate::DISCONNECT_NOT_SUPPORTED.into()));
            }
            let p = &mut st.phones[i];
            p.cfg.connected = false;
            p.line_id = None;
            p.calls.clear();
            Ok(st.snapshot(i))
        })
    }

    fn calls(&self, phone: &str) -> Result<Vec<LineCall>> {
        let st = self.lock();
        let i = st.usable(phone)?;
        Ok(st.phones[i].calls.clone())
    }

    fn answer(&self, phone: &str, call: Option<&str>, audio: Option<AudioTarget>) -> Result<LineCall> {
        let c = self.with_phone(phone, |st, i| {
            st.connected(i)?;
            let n = st.pick(i, call, &[CallStatus::Incoming], "There is no ringing call")?;
            if st.phones[i].calls[n].status != CallStatus::Incoming {
                return Err(Error::CallFailed("That call is not ringing, so it cannot be answered.".into()));
            }
            st.take_failure(FakeOp::Answer, i)?;
            if audio == Some(AudioTarget::Pc) && !st.phones[i].cfg.can_route {
                return Err(Error::CallFailed(NO_ROUTING.into()));
            }
            let c = &mut st.phones[i].calls[n];
            c.status = CallStatus::Talking;
            // Answering on the hands-free device brings the audio to it unless told otherwise.
            c.audio = audio.map(AudioRoute::from).unwrap_or(AudioRoute::Pc);
            Ok(c.clone())
        })?;
        let st = self.lock();
        if let Ok(i) = st.idx(phone) {
            self.emit_calls(&st, i);
        }
        Ok(c)
    }

    fn reject(&self, phone: &str, call: Option<&str>) -> Result<()> {
        self.with_phone(phone, |st, i| {
            st.connected(i)?;
            let n = st.pick(i, call, &[CallStatus::Incoming], "There is no ringing call")?;
            if st.phones[i].calls[n].status != CallStatus::Incoming {
                return Err(Error::CallFailed("That call is not ringing, so it cannot be declined.".into()));
            }
            st.take_failure(FakeOp::Reject, i)?;
            st.phones[i].calls[n].status = CallStatus::Ended;
            Ok(())
        })?;
        let mut st = self.lock();
        if let Ok(i) = st.idx(phone) {
            self.sweep_ended(&mut st, i);
        }
        Ok(())
    }

    fn hang_up(&self, phone: &str, call: Option<&str>) -> Result<()> {
        self.with_phone(phone, |st, i| {
            st.connected(i)?;
            let n = st.pick(
                i,
                call,
                &[CallStatus::Talking, CallStatus::Dialing, CallStatus::Held, CallStatus::Incoming],
                "There is no call to hang up",
            )?;
            st.take_failure(FakeOp::HangUp, i)?;
            st.phones[i].calls[n].status = CallStatus::Ended;
            Ok(())
        })?;
        let mut st = self.lock();
        if let Ok(i) = st.idx(phone) {
            self.sweep_ended(&mut st, i);
        }
        Ok(())
    }

    fn dial(&self, phone: &str, number: &str, audio: Option<AudioTarget>) -> Result<Option<LineCall>> {
        let number = normalize_number(number).map_err(Error::InvalidArgument)?;
        let c = self.with_phone(phone, |st, i| {
            st.connected(i)?;
            st.take_failure(FakeOp::Dial, i)?;
            if audio == Some(AudioTarget::Pc) && !st.phones[i].cfg.can_route {
                return Err(Error::CallFailed(NO_ROUTING.into()));
            }
            let route = audio.map(AudioRoute::from).unwrap_or(AudioRoute::Pc);
            let c = st.new_call(i, CallStatus::Dialing, CallDirection::Outgoing, Some(number.clone()), None, route);
            st.phones[i].calls.push(c.clone());
            Ok(c)
        })?;
        let st = self.lock();
        if let Ok(i) = st.idx(phone) {
            self.emit_calls(&st, i);
        }
        Ok(Some(c))
    }

    fn route_audio(&self, phone: &str, call: Option<&str>, to: AudioTarget) -> Result<LineCall> {
        let c = self.with_phone(phone, |st, i| {
            st.connected(i)?;
            let n = st.pick(i, call, &[CallStatus::Talking, CallStatus::Held, CallStatus::Dialing], "There is no call in progress")?;
            st.take_failure(FakeOp::Route, i)?;
            if to == AudioTarget::Pc && !st.phones[i].cfg.can_route {
                return Err(Error::CallFailed(NO_ROUTING.into()));
            }
            let c = &mut st.phones[i].calls[n];
            c.audio = to.into();
            Ok(c.clone())
        })?;
        let st = self.lock();
        if let Ok(i) = st.idx(phone) {
            self.emit_calls(&st, i);
        }
        Ok(c)
    }

    fn set_muted(&self, phone: &str, call: Option<&str>, muted: bool) -> Result<LineCall> {
        let c = self.with_phone(phone, |st, i| {
            st.connected(i)?;
            let n = st.pick(i, call, &[CallStatus::Talking, CallStatus::Held], "There is no call in progress")?;
            st.take_failure(FakeOp::Mute, i)?;
            let c = &mut st.phones[i].calls[n];
            c.muted = muted;
            Ok(c.clone())
        })?;
        let st = self.lock();
        if let Ok(i) = st.idx(phone) {
            self.emit_calls(&st, i);
        }
        Ok(c)
    }

    fn subscribe(&self) -> Subscription {
        self.hub.subscribe()
    }
}

pub(crate) const NO_ROUTING: &str = "This phone does not let the computer take the call audio right now (it reports that audio cannot be routed to this device). Check that \"Calls\" (phone audio) is allowed for this computer in the phone's Bluetooth settings.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_builds() {
        for (name, _) in SCENARIOS {
            assert!(FakeConfig::scenario(name).is_some(), "{name}");
        }
        assert!(FakeConfig::scenario("nope").is_none());
    }

    #[test]
    fn ops_parse() {
        assert_eq!("hang-up".parse::<FakeOp>().unwrap(), FakeOp::HangUp);
        assert_eq!("Connect".parse::<FakeOp>().unwrap(), FakeOp::Connect);
        assert!("fly".parse::<FakeOp>().is_err());
    }
}
