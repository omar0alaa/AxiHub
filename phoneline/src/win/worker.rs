//! The phone-line thread: owns every WinRT object, keeps the picture of phones, lines and calls
//! current from WinRT events, and runs the operations. Only this thread touches WinRT objects;
//! event handlers (on WinRT pool threads) post jobs here and return.

use super::{Job, hr_text, winrt_err};
use crate::backend::EventHub;
use crate::error::{Error, Result};
use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::ApplicationModel::Calls::{
    PhoneCall, PhoneCallAudioDevice, PhoneCallDirection, PhoneCallManager, PhoneCallOperationStatus, PhoneCallStatus, PhoneLine,
    PhoneLineTransportDevice, PhoneLineWatcher, PhoneLineWatcherEventArgs, TransportDeviceAudioRoutingStatus,
};
use windows::Devices::Enumeration::{DeviceAccessStatus, DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::{EventHandler, IPropertyValue, PropertyType, TypedEventHandler};
use windows::core::{GUID, HSTRING, IInspectable, Interface, Ref};
use windows_collections::{IIterable, IMapView};

const PROP_ADDRESS: &str = "System.DeviceInterface.Bluetooth.DeviceAddress";
/// Undocumented, but present on Windows 11 (found by the MyPhone author; seen in spike S5).
const PROP_CONNECTED: &str = "System.Devices.PhoneLineTransportDevice.Connected";

fn props(with_connected: bool) -> IIterable<HSTRING> {
    let mut v = vec![HSTRING::from(PROP_ADDRESS)];
    if with_connected {
        v.push(HSTRING::from(PROP_CONNECTED));
    }
    IIterable::from(v)
}

fn prop_value(map: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<IPropertyValue> {
    let k = HSTRING::from(key);
    if !map.HasKey(&k).unwrap_or(false) {
        return None;
    }
    map.Lookup(&k).ok()?.cast::<IPropertyValue>().ok()
}

fn read_address(map: &IMapView<HSTRING, IInspectable>) -> Option<String> {
    let v = prop_value(map, PROP_ADDRESS)?;
    match v.Type().ok()? {
        PropertyType::String => format_bt_address(&v.GetString().ok()?.to_string()),
        PropertyType::UInt64 => format_bt_address_u64(v.GetUInt64().ok()?),
        _ => None,
    }
}

fn read_connected(map: &IMapView<HSTRING, IInspectable>) -> Option<bool> {
    let v = prop_value(map, PROP_CONNECTED)?;
    if v.Type().ok()? == PropertyType::Boolean { v.GetBoolean().ok() } else { None }
}

fn guid_key(g: &GUID) -> String {
    format!("{g:?}")
}

fn conv_access(s: DeviceAccessStatus) -> AccessStatus {
    match s {
        DeviceAccessStatus::Allowed => AccessStatus::Allowed,
        DeviceAccessStatus::DeniedByUser => AccessStatus::DeniedByUser,
        DeviceAccessStatus::DeniedBySystem => AccessStatus::DeniedBySystem,
        _ => AccessStatus::Unspecified,
    }
}

fn conv_routing(s: TransportDeviceAudioRoutingStatus) -> AudioRoutingStatus {
    match s {
        TransportDeviceAudioRoutingStatus::CanRouteToLocalDevice => AudioRoutingStatus::CanRouteToPc,
        TransportDeviceAudioRoutingStatus::CannotRouteToLocalDevice => AudioRoutingStatus::CannotRouteToPc,
        _ => AudioRoutingStatus::Unknown,
    }
}

fn conv_status(s: PhoneCallStatus) -> CallStatus {
    match s {
        PhoneCallStatus::Incoming => CallStatus::Incoming,
        PhoneCallStatus::Dialing => CallStatus::Dialing,
        PhoneCallStatus::Talking => CallStatus::Talking,
        PhoneCallStatus::Held => CallStatus::Held,
        PhoneCallStatus::Lost => CallStatus::Lost,
        _ => CallStatus::Ended,
    }
}

fn conv_audio(a: PhoneCallAudioDevice) -> AudioRoute {
    match a {
        PhoneCallAudioDevice::LocalDevice => AudioRoute::Pc,
        PhoneCallAudioDevice::RemoteDevice => AudioRoute::Phone,
        _ => AudioRoute::Unknown,
    }
}

fn conv_direction(d: PhoneCallDirection) -> CallDirection {
    match d {
        PhoneCallDirection::Incoming => CallDirection::Incoming,
        PhoneCallDirection::Outgoing => CallDirection::Outgoing,
        _ => CallDirection::Unknown,
    }
}

fn target_device(t: AudioTarget) -> PhoneCallAudioDevice {
    match t {
        AudioTarget::Pc => PhoneCallAudioDevice::LocalDevice,
        AudioTarget::Phone => PhoneCallAudioDevice::RemoteDevice,
    }
}

/// `PhoneCallOperationStatus` as success or a sentence.
fn check_op(what: &str, s: PhoneCallOperationStatus) -> Result<()> {
    let why = match s {
        PhoneCallOperationStatus::Succeeded => return Ok(()),
        PhoneCallOperationStatus::TimedOut => "the phone did not respond in time",
        PhoneCallOperationStatus::ConnectionLost => "the Bluetooth connection to the phone was lost",
        PhoneCallOperationStatus::InvalidCallState => "the call is not in a state that allows this",
        _ => "the phone or Windows reported a failure",
    };
    Err(Error::CallFailed(format!("Could not {what}: {why}.")))
}

fn non_empty(s: windows::core::Result<HSTRING>) -> Option<String> {
    s.ok().map(|h| h.to_string()).filter(|s| !s.trim().is_empty())
}

struct Dev {
    key: String,
    id: String,
    name: String,
    address: Option<String>,
    obj: Option<PhoneLineTransportDevice>,
    obj_error: Option<String>,
    tokens: Vec<(bool, i64)>,
    access: Option<AccessStatus>,
    connected_prop: Option<bool>,
    connecting: bool,
    last_error: Option<String>,
}

struct LineEntry {
    line: PhoneLine,
    phone_key: Option<String>,
    token: Option<i64>,
}

struct Tracked {
    call: PhoneCall,
    phone_key: String,
    tokens: Vec<(u8, i64)>,
    /// No longer in the line's active calls: reported once as ended, then dropped.
    gone: bool,
}

pub(crate) struct Worker {
    hub: Arc<EventHub>,
    tx: Sender<Job>,
    identity: bool,
    pub shutdown: bool,
    phones: Vec<Dev>,
    lines: HashMap<String, LineEntry>,
    calls: HashMap<String, Tracked>,
    published: HashMap<String, PhoneStatus>,
    published_calls: HashMap<String, Vec<LineCall>>,
    device_watcher: Option<DeviceWatcher>,
    line_watcher: Option<PhoneLineWatcher>,
    call_state_token: Option<i64>,
}

impl Worker {
    pub fn new(hub: Arc<EventHub>, tx: Sender<Job>, identity: bool) -> Self {
        Worker {
            hub,
            tx,
            identity,
            shutdown: false,
            phones: Vec::new(),
            lines: HashMap::new(),
            calls: HashMap::new(),
            published: HashMap::new(),
            published_calls: HashMap::new(),
            device_watcher: None,
            line_watcher: None,
            call_state_token: None,
        }
    }

    /// Post a job to this thread from a WinRT event handler.
    fn poster(&self) -> impl Fn(Job) + Send + Sync + Clone + 'static {
        let tx = self.tx.clone();
        move |job: Job| {
            let _ = tx.send(job);
        }
    }

    // ------------------------------------------------------------ start and stop

    /// Start watching phones, lines and calls; signal `ready` once the first enumeration is in.
    pub fn start(&mut self, ready: SyncSender<()>) {
        let done: Arc<(Mutex<u8>, Condvar)> = Arc::default();
        let mut expected = 0u8;
        if self.start_device_watcher(done.clone()) {
            expected += 1;
        }
        self.start_call_events();
        if self.start_line_watcher(done.clone()) {
            expected += 1;
        }
        let (m, cv) = &*done;
        if let Ok(g) = m.lock() {
            let _ = cv.wait_timeout_while(g, Duration::from_secs(5), |n| *n < expected);
        }
        // The watchers' first results are queued as jobs by now; answer after them.
        let _ = self.tx.send(Box::new(move |_w: &mut Worker| {
            let _ = ready.send(());
        }));
    }

    fn start_device_watcher(&mut self, done: Arc<(Mutex<u8>, Condvar)>) -> bool {
        let Ok(sel) = PhoneLineTransportDevice::GetDeviceSelector() else { return false };
        // The Connected property is undocumented; fall back without it if Windows rejects it.
        let w = match DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&sel, &props(true))
            .or_else(|_| DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&sel, &props(false)))
        {
            Ok(w) => w,
            Err(_) => return false,
        };
        let post = self.poster();
        let p = post.clone();
        let _ = w.Added(&TypedEventHandler::new(move |_, d: Ref<DeviceInformation>| {
            if let Some(d) = d.as_ref() {
                let id = d.Id().map(|s| s.to_string()).unwrap_or_default();
                let name = d.Name().map(|s| s.to_string()).unwrap_or_default();
                let (address, connected) = d.Properties().map(|m| (read_address(&m), read_connected(&m))).unwrap_or((None, None));
                if !id.is_empty() {
                    p(Box::new(move |w: &mut Worker| w.on_device_added(id, name, address, connected)));
                }
            }
            Ok(())
        }));
        let p = post.clone();
        let _ = w.Updated(&TypedEventHandler::new(move |_, u: Ref<DeviceInformationUpdate>| {
            if let Some(u) = u.as_ref() {
                let id = u.Id().map(|s| s.to_string()).unwrap_or_default();
                let connected = u.Properties().ok().and_then(|m| read_connected(&m));
                p(Box::new(move |w: &mut Worker| w.on_device_updated(&id, connected)));
            }
            Ok(())
        }));
        let p = post.clone();
        let _ = w.Removed(&TypedEventHandler::new(move |_, u: Ref<DeviceInformationUpdate>| {
            if let Some(u) = u.as_ref() {
                let id = u.Id().map(|s| s.to_string()).unwrap_or_default();
                p(Box::new(move |w: &mut Worker| w.on_device_removed(&id)));
            }
            Ok(())
        }));
        let _ = w.EnumerationCompleted(&TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
            let (m, cv) = &*done;
            if let Ok(mut n) = m.lock() {
                *n += 1;
            }
            cv.notify_all();
            Ok(())
        }));
        if w.Start().is_err() {
            return false;
        }
        self.device_watcher = Some(w);
        true
    }

    fn start_call_events(&mut self) {
        let post = self.poster();
        // Fires once as soon as it is attached (seen in spike S5), which also does a first scan.
        self.call_state_token = PhoneCallManager::CallStateChanged(&EventHandler::<IInspectable>::new(move |_, _| {
            post(Box::new(|w: &mut Worker| w.refresh_all_calls()));
            Ok(())
        }))
        .ok();
    }

    fn start_line_watcher(&mut self, done: Arc<(Mutex<u8>, Condvar)>) -> bool {
        let Ok(store) = PhoneCallManager::RequestStoreAsync().and_then(|o| o.join()) else { return false };
        let Ok(w) = store.RequestLineWatcher() else { return false };
        let post = self.poster();
        for updated in [false, true] {
            let p = post.clone();
            let h = TypedEventHandler::new(move |_, a: Ref<PhoneLineWatcherEventArgs>| {
                if let Some(a) = a.as_ref() {
                    let id = a.LineId()?;
                    p(Box::new(move |w: &mut Worker| w.track_line(id)));
                }
                Ok(())
            });
            let _ = if updated { w.LineUpdated(&h) } else { w.LineAdded(&h) };
        }
        let p = post.clone();
        let _ = w.LineRemoved(&TypedEventHandler::new(move |_, a: Ref<PhoneLineWatcherEventArgs>| {
            if let Some(a) = a.as_ref() {
                let id = a.LineId()?;
                p(Box::new(move |w: &mut Worker| w.untrack_line(&id)));
            }
            Ok(())
        }));
        let _ = w.EnumerationCompleted(&TypedEventHandler::<PhoneLineWatcher, IInspectable>::new(move |_, _| {
            let (m, cv) = &*done;
            if let Ok(mut n) = m.lock() {
                *n += 1;
            }
            cv.notify_all();
            Ok(())
        }));
        if w.Start().is_err() {
            return false;
        }
        self.line_watcher = Some(w);
        true
    }

    /// Stop watchers and detach every handler (they hold senders to this thread's queue).
    pub fn teardown(&mut self) {
        if let Some(w) = self.device_watcher.take() {
            let _ = w.Stop();
        }
        if let Some(w) = self.line_watcher.take() {
            let _ = w.Stop();
        }
        if let Some(t) = self.call_state_token.take() {
            let _ = PhoneCallManager::RemoveCallStateChanged(t);
        }
        for d in &mut self.phones {
            if let Some(o) = &d.obj {
                for (routing, t) in d.tokens.drain(..) {
                    let _ = if routing { o.RemoveAudioRoutingStatusChanged(t) } else { o.RemoveInBandRingingEnabledChanged(t) };
                }
            }
        }
        for (_, e) in self.lines.drain() {
            if let Some(t) = e.token {
                let _ = e.line.RemoveLineChanged(t);
            }
        }
        for (_, t) in self.calls.drain() {
            Self::detach_call(&t);
        }
    }

    fn detach_call(t: &Tracked) {
        for (kind, tok) in &t.tokens {
            let _ = match kind {
                0 => t.call.RemoveStatusChanged(*tok),
                1 => t.call.RemoveAudioDeviceChanged(*tok),
                _ => t.call.RemoveIsMutedChanged(*tok),
            };
        }
    }

    // ------------------------------------------------------------ phones

    fn find(&self, key: &str) -> Option<usize> {
        self.phones.iter().position(|d| d.key == key)
    }

    fn index(&self, phone: &str) -> Result<usize> {
        self.find(&phone.to_lowercase()).ok_or_else(|| {
            Error::PhoneNotFound(format!("No paired phone that offers calls has the id {phone:?}. It may have been removed from Bluetooth settings, or Bluetooth is off."))
        })
    }

    fn on_device_added(&mut self, id: String, name: String, address: Option<String>, connected: Option<bool>) {
        let key = id.to_lowercase();
        if let Some(i) = self.find(&key) {
            let d = &mut self.phones[i];
            if !name.is_empty() {
                d.name = name;
            }
            d.address = address.or(d.address.take());
            d.connected_prop = connected.or(d.connected_prop);
        } else {
            let mut d = Dev {
                key: key.clone(),
                id,
                name,
                address,
                obj: None,
                obj_error: None,
                tokens: Vec::new(),
                access: None,
                connected_prop: connected,
                connecting: false,
                last_error: None,
            };
            self.attach_object(&mut d);
            self.phones.push(d);
        }
        self.publish(&key);
    }

    /// Create the one `PhoneLineTransportDevice` object this phone will use for the whole
    /// session (access is granted per object) and listen to its changes.
    fn attach_object(&self, d: &mut Dev) {
        match PhoneLineTransportDevice::FromId(&HSTRING::from(d.id.as_str())) {
            Ok(o) => {
                for routing in [true, false] {
                    let post = self.poster();
                    let key = d.key.clone();
                    let h = TypedEventHandler::<PhoneLineTransportDevice, IInspectable>::new(move |_, _| {
                        let key = key.clone();
                        post(Box::new(move |w: &mut Worker| w.publish(&key)));
                        Ok(())
                    });
                    let t = if routing { o.AudioRoutingStatusChanged(&h) } else { o.InBandRingingEnabledChanged(&h) };
                    if let Ok(t) = t {
                        d.tokens.push((routing, t));
                    }
                }
                d.obj = Some(o);
                d.obj_error = None;
            }
            Err(e) => d.obj_error = Some(format!("Windows could not open this phone as a phone-line device: {}", hr_text(&e))),
        }
    }

    fn on_device_updated(&mut self, id: &str, connected: Option<bool>) {
        let key = id.to_lowercase();
        if let Some(i) = self.find(&key) {
            if connected.is_some() {
                self.phones[i].connected_prop = connected;
            }
            self.publish(&key);
        }
    }

    fn on_device_removed(&mut self, id: &str) {
        let key = id.to_lowercase();
        if let Some(i) = self.find(&key) {
            let mut d = self.phones.remove(i);
            if let Some(o) = &d.obj {
                for (routing, t) in d.tokens.drain(..) {
                    let _ = if routing { o.RemoveAudioRoutingStatusChanged(t) } else { o.RemoveInBandRingingEnabledChanged(t) };
                }
            }
            self.published.remove(&key);
            self.hub.emit(PhoneLineEvent::PhoneRemoved { phone_id: d.id });
        }
    }

    fn line_of(&self, key: &str) -> Option<&LineEntry> {
        self.lines.values().find(|l| l.phone_key.as_deref() == Some(key))
    }

    fn compute(&self, i: usize) -> PhoneStatus {
        let d = &self.phones[i];
        let registered = d.obj.as_ref().and_then(|o| o.IsRegistered().ok());
        let audio_routing = d.obj.as_ref().and_then(|o| o.AudioRoutingStatus().ok()).map(conv_routing);
        let in_band_ringing = d.obj.as_ref().and_then(|o| o.InBandRingingEnabled().ok());
        let line = self.line_of(&d.key).map(|e| LineInfo {
            id: e.line.Id().map(|g| guid_key(&g)).unwrap_or_default(),
            name: e.line.DisplayName().map(|s| s.to_string()).unwrap_or_default(),
            can_dial: e.line.CanDial().unwrap_or(false),
            network_name: non_empty(e.line.NetworkName()),
        });
        let connected = d.connected_prop.or_else(|| registered.map(|r| r && line.is_some()));
        let mut other: Option<String> = None;
        let state = if !self.identity {
            PhoneState::NoIdentity
        } else if let Some(e) = &d.obj_error {
            other = Some(e.clone());
            PhoneState::Error
        } else if matches!(d.access, Some(AccessStatus::DeniedBySystem | AccessStatus::DeniedByUser)) {
            PhoneState::AccessDenied
        } else if registered == Some(false) {
            PhoneState::NotRegistered
        } else if registered.is_none() {
            other = Some("Windows did not report whether AxiHub is registered for this phone.".into());
            PhoneState::Error
        } else if d.connecting {
            PhoneState::Connecting
        } else if connected == Some(true) {
            PhoneState::Connected
        } else {
            PhoneState::Registered
        };
        PhoneStatus {
            id: d.id.clone(),
            name: d.name.clone(),
            address: d.address.clone(),
            state,
            detail: state_detail(state, d.access, other.as_deref()),
            registered,
            connected,
            access: d.access,
            audio_routing,
            in_band_ringing,
            line,
            last_error: d.last_error.clone(),
        }
    }

    /// Announce the phone's state if it changed since the last announcement.
    fn publish(&mut self, key: &str) {
        let Some(i) = self.find(key) else { return };
        let s = self.compute(i);
        match self.published.get(key) {
            Some(old) if *old == s => {}
            Some(_) => {
                self.published.insert(key.to_string(), s.clone());
                self.hub.emit(PhoneLineEvent::PhoneChanged { phone: s });
            }
            None => {
                self.published.insert(key.to_string(), s.clone());
                self.hub.emit(PhoneLineEvent::PhoneAdded { phone: s });
            }
        }
    }

    pub fn list(&self) -> Vec<PhoneStatus> {
        (0..self.phones.len()).map(|i| self.compute(i)).collect()
    }

    pub fn status(&self, phone: &str) -> Result<PhoneStatus> {
        Ok(self.compute(self.index(phone)?))
    }

    // ------------------------------------------------------------ lines and calls

    fn track_line(&mut self, id: GUID) {
        let key = guid_key(&id);
        let line = match self.lines.get(&key) {
            Some(e) => e.line.clone(),
            None => match PhoneLine::FromIdAsync(id).and_then(|o| o.join()) {
                Ok(l) => l,
                Err(_) => return,
            },
        };
        let phone_key = non_empty(line.TransportDeviceId()).map(|s| s.to_lowercase());
        if !self.lines.contains_key(&key) {
            let post = self.poster();
            let pk = phone_key.clone();
            let token = line
                .LineChanged(&TypedEventHandler::<PhoneLine, IInspectable>::new(move |_, _| {
                    if let Some(pk) = pk.clone() {
                        post(Box::new(move |w: &mut Worker| w.publish(&pk)));
                    }
                    Ok(())
                }))
                .ok();
            self.lines.insert(key, LineEntry { line, phone_key: phone_key.clone(), token });
        }
        // Lines without a transport device (VoIP apps) are not phones; they are ignored.
        if let Some(pk) = phone_key {
            self.refresh_calls(&pk);
            self.publish(&pk);
        }
    }

    fn untrack_line(&mut self, id: &GUID) {
        if let Some(e) = self.lines.remove(&guid_key(id)) {
            if let Some(t) = e.token {
                let _ = e.line.RemoveLineChanged(t);
            }
            if let Some(pk) = e.phone_key {
                self.refresh_calls(&pk);
                self.publish(&pk);
            }
        }
    }

    fn refresh_all_calls(&mut self) {
        let mut keys: HashSet<String> = self.lines.values().filter_map(|l| l.phone_key.clone()).collect();
        keys.extend(self.calls.values().map(|t| t.phone_key.clone()));
        for k in keys {
            self.refresh_calls(&k);
        }
    }

    fn track_call(&mut self, call: PhoneCall, phone_key: &str) {
        let Ok(id) = call.CallId().map(|s| s.to_string()) else { return };
        if let Some(t) = self.calls.get_mut(&id) {
            t.gone = false;
            return;
        }
        let mut tokens = Vec::new();
        for kind in 0u8..3 {
            let post = self.poster();
            let cid = id.clone();
            let h = TypedEventHandler::<PhoneCall, IInspectable>::new(move |_, _| {
                let cid = cid.clone();
                post(Box::new(move |w: &mut Worker| w.on_call_changed(&cid)));
                Ok(())
            });
            let t = match kind {
                0 => call.StatusChanged(&h),
                1 => call.AudioDeviceChanged(&h),
                _ => call.IsMutedChanged(&h),
            };
            if let Ok(t) = t {
                tokens.push((kind, t));
            }
        }
        self.calls.insert(id, Tracked { call, phone_key: phone_key.to_string(), tokens, gone: false });
    }

    fn on_call_changed(&mut self, call_id: &str) {
        if let Some(pk) = self.calls.get(call_id).map(|t| t.phone_key.clone()) {
            self.refresh_calls(&pk);
        }
    }

    /// Read the active calls on the phone's lines, report the result, and drop calls that ended.
    fn refresh_calls(&mut self, pk: &str) {
        let mut active: HashSet<String> = HashSet::new();
        let lines: Vec<PhoneLine> = self.lines.values().filter(|l| l.phone_key.as_deref() == Some(pk)).map(|l| l.line.clone()).collect();
        for line in lines {
            let Ok(res) = line.GetAllActivePhoneCallsAsync().and_then(|o| o.join()) else { continue };
            let Ok(list) = res.AllActivePhoneCalls() else { continue };
            for n in 0..list.Size().unwrap_or(0) {
                if let Ok(c) = list.GetAt(n)
                    && let Ok(id) = c.CallId()
                {
                    active.insert(id.to_string());
                    self.track_call(c, pk);
                }
            }
        }
        for (id, t) in self.calls.iter_mut() {
            if t.phone_key == pk && !active.contains(id) {
                t.gone = true;
            }
        }
        self.publish_calls(pk);
        let ended: Vec<String> = self
            .calls
            .iter()
            .filter(|(_, t)| t.phone_key == pk && (t.gone || !t.call.Status().map(conv_status).unwrap_or(CallStatus::Ended).is_live()))
            .map(|(id, _)| id.clone())
            .collect();
        if !ended.is_empty() {
            for id in ended {
                if let Some(t) = self.calls.remove(&id) {
                    Self::detach_call(&t);
                }
            }
            self.publish_calls(pk);
        }
    }

    fn phone_id_for(&self, pk: &str) -> String {
        self.find(pk).map(|i| self.phones[i].id.clone()).unwrap_or_else(|| pk.to_string())
    }

    fn line_call(&self, t: &Tracked) -> LineCall {
        let c = &t.call;
        let live = c.Status().map(conv_status).unwrap_or(CallStatus::Ended);
        let status = if t.gone && live.is_live() { CallStatus::Ended } else { live };
        let info = c.GetPhoneCallInfo().ok();
        LineCall {
            id: c.CallId().map(|s| s.to_string()).unwrap_or_default(),
            phone_id: self.phone_id_for(&t.phone_key),
            status,
            direction: info.as_ref().and_then(|i| i.CallDirection().ok()).map(conv_direction).unwrap_or(CallDirection::Unknown),
            number: info.as_ref().and_then(|i| non_empty(i.PhoneNumber())),
            name: info.as_ref().and_then(|i| non_empty(i.DisplayName())),
            audio: c.AudioDevice().map(conv_audio).unwrap_or(AudioRoute::Unknown),
            muted: c.IsMuted().unwrap_or(false),
            hold_supported: info.as_ref().and_then(|i| i.IsHoldSupported().ok()),
            started_at: info.as_ref().and_then(|i| i.StartTime().ok()).and_then(|t| filetime_to_unix_ms(t.UniversalTime)),
        }
    }

    fn snapshot_calls(&self, pk: &str) -> Vec<LineCall> {
        let mut v: Vec<LineCall> = self.calls.values().filter(|t| t.phone_key == pk).map(|t| self.line_call(t)).collect();
        v.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id)));
        v
    }

    fn publish_calls(&mut self, pk: &str) {
        let now = self.snapshot_calls(pk);
        if self.published_calls.get(pk) != Some(&now) {
            self.published_calls.insert(pk.to_string(), now.clone());
            self.hub.emit(PhoneLineEvent::CallsChanged { phone_id: self.phone_id_for(pk), calls: now });
        }
    }

    // ------------------------------------------------------------ operations

    fn need_identity(&self) -> Result<()> {
        if self.identity { Ok(()) } else { Err(Error::no_identity()) }
    }

    /// Run an operation on one phone: remember a failure on the phone, then announce its state.
    fn op<T>(&mut self, phone: &str, f: impl FnOnce(&mut Self, usize) -> Result<T>) -> Result<T> {
        let i = self.index(phone)?;
        let key = self.phones[i].key.clone();
        let r = f(self, i);
        // "Nothing to act on", a bad argument or missing identity is not the phone's fault.
        if let (Err(e), Some(i)) = (&r, self.find(&key))
            && !matches!(e, Error::NoCall(_) | Error::InvalidArgument(_) | Error::NoIdentity(_) | Error::NotSupported(_))
        {
            self.phones[i].last_error = Some(e.to_string());
        }
        self.publish(&key);
        r
    }

    fn object(&mut self, i: usize) -> Result<PhoneLineTransportDevice> {
        if self.phones[i].obj.is_none() {
            let mut d = std::mem::replace(
                &mut self.phones[i],
                Dev {
                    key: String::new(),
                    id: String::new(),
                    name: String::new(),
                    address: None,
                    obj: None,
                    obj_error: None,
                    tokens: vec![],
                    access: None,
                    connected_prop: None,
                    connecting: false,
                    last_error: None,
                },
            );
            self.attach_object(&mut d);
            self.phones[i] = d;
        }
        self.phones[i].obj.clone().ok_or_else(|| Error::Platform(self.phones[i].obj_error.clone().unwrap_or_else(|| "The phone could not be opened.".into())))
    }

    /// `RequestAccessAsync()` on this phone's object. Register, unregister and connect fail with
    /// E_ACCESSDENIED on an object that has not been granted access, so they all come here first.
    fn access(&mut self, i: usize) -> Result<PhoneLineTransportDevice> {
        self.need_identity()?;
        let obj = self.object(i)?;
        let s = obj.RequestAccessAsync().and_then(|o| o.join()).map_err(|e| winrt_err("the access request", &e))?;
        let a = conv_access(s);
        self.phones[i].access = Some(a);
        match a {
            AccessStatus::Allowed => Ok(obj),
            AccessStatus::DeniedByUser => Err(Error::AccessDenied(DENIED_BY_USER.into())),
            _ => Err(Error::AccessDenied(DENIED_BY_SYSTEM.into())),
        }
    }

    pub fn request_access(&mut self, phone: &str) -> Result<PhoneStatus> {
        self.op(phone, |w, i| w.access(i).map(|_| ()))?;
        self.status(phone)
    }

    pub fn register(&mut self, phone: &str) -> Result<PhoneStatus> {
        self.op(phone, |w, i| {
            let obj = w.access(i)?;
            if !obj.IsRegistered().unwrap_or(false) {
                obj.RegisterApp().map_err(|e| winrt_err("registering AxiHub for the phone", &e))?;
                let mut ok = false;
                for _ in 0..10 {
                    if obj.IsRegistered().unwrap_or(false) {
                        ok = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                if !ok {
                    return Err(Error::Platform("Windows accepted the registration but still reports AxiHub as not registered for this phone after 2 s.".into()));
                }
            }
            w.phones[i].last_error = None;
            Ok(())
        })?;
        self.status(phone)
    }

    pub fn unregister(&mut self, phone: &str) -> Result<PhoneStatus> {
        self.op(phone, |w, i| {
            let obj = w.access(i)?;
            if obj.IsRegistered().unwrap_or(false) {
                obj.UnregisterApp().map_err(|e| winrt_err("unregistering AxiHub from the phone", &e))?;
            }
            w.phones[i].last_error = None;
            Ok(())
        })?;
        self.status(phone)
    }

    pub fn connect(&mut self, phone: &str) -> Result<PhoneStatus> {
        self.op(phone, |w, i| {
            let obj = w.access(i)?;
            let name = w.phones[i].name.clone();
            if !obj.IsRegistered().unwrap_or(false) {
                return Err(Error::NotRegistered(format!("AxiHub is not registered for {name}. Register it first.")));
            }
            w.phones[i].connecting = true;
            let key = w.phones[i].key.clone();
            w.publish(&key);
            let r = obj.ConnectAsync().and_then(|o| o.join());
            if let Some(i) = w.find(&key) {
                w.phones[i].connecting = false;
            }
            let ok = r.map_err(|e| winrt_err("connecting the hands-free link", &e))?;
            if !ok {
                return Err(Error::Platform(format!(
                    "{name} did not accept the hands-free connection. Check that the phone is in range, Bluetooth is on, and \"Calls\" (phone audio) is allowed for this computer in the phone's Bluetooth settings."
                )));
            }
            // The device watcher reports Connected too, but read it now for a current answer.
            if let Some(i) = w.find(&key) {
                let id = HSTRING::from(w.phones[i].id.as_str());
                if let Ok(info) = DeviceInformation::CreateFromIdAsyncAdditionalProperties(&id, &props(true)).and_then(|o| o.join())
                    && let Some(c) = info.Properties().ok().and_then(|m| read_connected(&m))
                {
                    w.phones[i].connected_prop = Some(c);
                }
                w.phones[i].last_error = None;
            }
            Ok(())
        })?;
        self.status(phone)
    }

    pub fn calls(&mut self, phone: &str) -> Result<Vec<LineCall>> {
        let i = self.index(phone)?;
        let key = self.phones[i].key.clone();
        self.refresh_calls(&key);
        Ok(self.snapshot_calls(&key).into_iter().filter(|c| c.status.is_live()).collect())
    }

    /// The call an operation means: by id, or the first tracked call whose status is in `want`.
    fn pick(&mut self, i: usize, call: Option<&str>, want: &[PhoneCallStatus], none: &str) -> Result<PhoneCall> {
        let key = self.phones[i].key.clone();
        let name = self.phones[i].name.clone();
        self.refresh_calls(&key);
        if let Some(id) = call {
            if let Some(t) = self.calls.get(id).filter(|t| t.phone_key == key) {
                return Ok(t.call.clone());
            }
            return PhoneCall::GetFromId(&HSTRING::from(id)).map_err(|_| Error::NoCall(format!("There is no call {id:?} in progress on {name}.")));
        }
        for w in want {
            if let Some(t) = self.calls.values().find(|t| t.phone_key == key && !t.gone && t.call.Status().ok() == Some(*w)) {
                return Ok(t.call.clone());
            }
        }
        Err(Error::NoCall(format!("{none} on {name}.")))
    }

    fn snapshot_of(&mut self, i: usize, call: &PhoneCall) -> LineCall {
        let key = self.phones[i].key.clone();
        self.refresh_calls(&key);
        let id = call.CallId().map(|s| s.to_string()).unwrap_or_default();
        match self.calls.get(&id) {
            Some(t) => self.line_call(t),
            None => self.line_call(&Tracked { call: call.clone(), phone_key: key, tokens: vec![], gone: false }),
        }
    }

    fn route(&mut self, i: usize, call: &PhoneCall, to: AudioTarget, settle: bool) -> Result<()> {
        if to == AudioTarget::Pc {
            let st = self.phones[i].obj.as_ref().and_then(|o| o.AudioRoutingStatus().ok());
            if st == Some(TransportDeviceAudioRoutingStatus::CannotRouteToLocalDevice) {
                return Err(Error::CallFailed(crate::fake::NO_ROUTING.into()));
            }
        }
        if settle {
            // Right after answering or dialling the audio is still being set up.
            std::thread::sleep(Duration::from_millis(600));
        }
        let want = target_device(to);
        if call.AudioDevice().ok() == Some(want) {
            return Ok(());
        }
        let s = call.ChangeAudioDeviceAsync(want).and_then(|o| o.join()).map_err(|e| winrt_err("moving the call audio", &e))?;
        check_op(if to == AudioTarget::Pc { "move the call audio to this computer" } else { "move the call audio to the phone" }, s)
    }

    pub fn answer(&mut self, phone: &str, call: Option<&str>, audio: Option<AudioTarget>) -> Result<LineCall> {
        self.op(phone, |w, i| {
            w.need_identity()?;
            let c = w.pick(i, call, &[PhoneCallStatus::Incoming], "There is no ringing call")?;
            let s = c.AcceptIncomingAsync().and_then(|o| o.join()).map_err(|e| winrt_err("answering the call", &e))?;
            check_op("answer the call", s)?;
            if let Some(t) = audio {
                w.route(i, &c, t, true).map_err(|e| Error::CallFailed(format!("The call was answered, but its audio could not be moved: {e}")))?;
            }
            Ok(w.snapshot_of(i, &c))
        })
    }

    pub fn reject(&mut self, phone: &str, call: Option<&str>) -> Result<()> {
        self.op(phone, |w, i| {
            w.need_identity()?;
            let c = w.pick(i, call, &[PhoneCallStatus::Incoming], "There is no ringing call")?;
            let s = c.RejectIncomingAsync().and_then(|o| o.join()).map_err(|e| winrt_err("declining the call", &e))?;
            check_op("decline the call", s)?;
            let key = w.phones[i].key.clone();
            w.refresh_calls(&key);
            Ok(())
        })
    }

    pub fn hang_up(&mut self, phone: &str, call: Option<&str>) -> Result<()> {
        self.op(phone, |w, i| {
            w.need_identity()?;
            let want = [PhoneCallStatus::Talking, PhoneCallStatus::Dialing, PhoneCallStatus::Held, PhoneCallStatus::Incoming];
            let c = w.pick(i, call, &want, "There is no call to hang up")?;
            let s = c.EndAsync().and_then(|o| o.join()).map_err(|e| winrt_err("hanging up", &e))?;
            check_op("hang up", s)?;
            let key = w.phones[i].key.clone();
            w.refresh_calls(&key);
            Ok(())
        })
    }

    pub fn dial(&mut self, phone: &str, number: &str, audio: Option<AudioTarget>) -> Result<Option<LineCall>> {
        self.op(phone, |w, i| {
            w.need_identity()?;
            let key = w.phones[i].key.clone();
            let name = w.phones[i].name.clone();
            let line = w
                .lines
                .values()
                .find(|l| l.phone_key.as_deref() == Some(key.as_str()) && l.line.CanDial().unwrap_or(false))
                .map(|l| l.line.clone())
                .ok_or_else(|| Error::NotConnected(format!("There is no phone line for {name} that can dial. Connect the hands-free link first.")))?;
            let n = HSTRING::from(number);
            let res = line.DialWithResultAsync(&n, &n).and_then(|o| o.join()).map_err(|e| winrt_err("dialling", &e))?;
            check_op(&format!("dial {number}"), res.DialCallStatus().map_err(|e| winrt_err("dialling", &e))?)?;
            // The result does not always carry the call (the line watcher still reports it).
            let Ok(c) = res.DialedCall() else {
                w.refresh_calls(&key);
                return Ok(None);
            };
            w.track_call(c.clone(), &key);
            if let Some(t) = audio {
                w.route(i, &c, t, true).map_err(|e| Error::CallFailed(format!("The call was placed, but its audio could not be moved: {e}")))?;
            }
            Ok(Some(w.snapshot_of(i, &c)))
        })
    }

    pub fn route_audio(&mut self, phone: &str, call: Option<&str>, to: AudioTarget) -> Result<LineCall> {
        self.op(phone, |w, i| {
            w.need_identity()?;
            let want = [PhoneCallStatus::Talking, PhoneCallStatus::Held, PhoneCallStatus::Dialing, PhoneCallStatus::Incoming];
            let c = w.pick(i, call, &want, "There is no call in progress")?;
            w.route(i, &c, to, false)?;
            Ok(w.snapshot_of(i, &c))
        })
    }

    pub fn set_muted(&mut self, phone: &str, call: Option<&str>, muted: bool) -> Result<LineCall> {
        self.op(phone, |w, i| {
            w.need_identity()?;
            let c = w.pick(i, call, &[PhoneCallStatus::Talking, PhoneCallStatus::Held], "There is no call in progress")?;
            let s = if muted { c.MuteAsync() } else { c.UnmuteAsync() }.and_then(|o| o.join()).map_err(|e| winrt_err("muting", &e))?;
            check_op(if muted { "mute the call" } else { "unmute the call" }, s)?;
            Ok(w.snapshot_of(i, &c))
        })
    }
}
