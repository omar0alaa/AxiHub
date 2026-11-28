//! The capability framework: what this device offers in its hello, who may exchange what with
//! whom, and where a capability's control messages go.
//!
//! - A capability is offered with roles (`source` provides, `sink` consumes) and a version. A
//!   feature works between two devices when one offers a role and the other its counterpart.
//! - Every exchange is checked in both directions: this device sends as `source` only to a
//!   device whose last hello offers `sink` (and the other way round for receiving), and never to
//!   or from a device for which the user switched the capability off (`set_capability_enabled`).
//! - Control messages are named `<capability>.<action>`; `route` hands each to its module after
//!   the generic check (capability announced by the peer and not switched off). The modules check
//!   the role, because some messages flow from sink to source (a dismissal, a reply).
//! - Bulk content travels on data streams (`streams`).
//! - Peers that do not announce a capability never receive its messages, so the phase 1 apps
//!   (core 0.2.1, which announce only `status`) are unaffected.

use std::sync::Arc;

use iroh::EndpointId;

use crate::{
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    hub::Inner,
    net::short,
    protocol::Envelope,
    types::{Capability, CapabilityRole, HubConfig},
};

pub const STATUS: &str = "status";
pub const CLIPBOARD: &str = "clipboard";
pub const NOTIFICATIONS: &str = "notifications";
pub const FILES: &str = "files";
pub const LINK: &str = "link";
pub const RING: &str = "ring";
pub const SMS: &str = "sms";
pub const CALLS: &str = "calls";
pub const MEDIA: &str = "media";
pub const STORAGE: &str = "storage";
pub const SCREEN: &str = "screen";

/// Version of each capability's messages, announced in the hello.
pub const CLIPBOARD_VERSION: u32 = 1;
/// 2 (core 0.6.0): a source also answers `notifications.apps` and `notifications.set_mode` and
/// sends `notifications.apps_changed`. Version 1 sources (0.4.0) refuse those requests.
pub const NOTIFICATIONS_VERSION: u32 = 2;
pub const FILES_VERSION: u32 = 1;
pub const LINK_VERSION: u32 = 1;
pub const RING_VERSION: u32 = 1;
pub const SMS_VERSION: u32 = 1;
pub const CALLS_VERSION: u32 = 1;
pub const MEDIA_VERSION: u32 = 1;
pub const STORAGE_VERSION: u32 = 1;
pub const SCREEN_VERSION: u32 = 1;

/// What this device offers in its hello. Everything is offered both ways except the source roles
/// only a shell with the platform's access can fill: notifications (`notification_source`), SMS
/// and calls (the phone line: `sms_source`, `calls_source`), media (`media_source`), storage
/// (while a provider serves at least one root: `storage_source`) and the screen
/// (`screen_source`; its sink role too only with `screen_sink`). A capability with no role is
/// left out.
pub fn own_capabilities(config: &HubConfig, storage_source: bool) -> Vec<Capability> {
    use CapabilityRole::{Sink, Source};
    let both = || vec![Source, Sink];
    let sink_or_both = |source: bool| if source { both() } else { vec![Sink] };
    let cap = |id: &str, roles: Vec<CapabilityRole>, version: u32| Capability { id: id.into(), roles, version };
    let screen: Vec<CapabilityRole> = [(config.screen_source, Source), (config.screen_sink, Sink)].into_iter().filter_map(|(on, r)| on.then_some(r)).collect();
    let mut all = vec![
        cap(STATUS, both(), crate::status::CAPABILITY_VERSION),
        cap(CLIPBOARD, both(), CLIPBOARD_VERSION),
        cap(NOTIFICATIONS, sink_or_both(config.notification_source), NOTIFICATIONS_VERSION),
        cap(FILES, both(), FILES_VERSION),
        cap(LINK, both(), LINK_VERSION),
        cap(RING, both(), RING_VERSION),
        cap(SMS, sink_or_both(config.sms_source), SMS_VERSION),
        cap(CALLS, sink_or_both(config.calls_source), CALLS_VERSION),
        cap(MEDIA, sink_or_both(config.media_source), MEDIA_VERSION),
        cap(STORAGE, sink_or_both(storage_source), STORAGE_VERSION),
    ];
    if !screen.is_empty() {
        all.push(cap(SCREEN, screen, SCREEN_VERSION));
    }
    all
}

/// The role the other device must offer for this device to act as `mine`.
pub fn counterpart(mine: CapabilityRole) -> CapabilityRole {
    match mine {
        CapabilityRole::Source => CapabilityRole::Sink,
        CapabilityRole::Sink => CapabilityRole::Source,
    }
}

/// The rule, on plain data so it can be tested: this device offers `mine` for `cap`, the other
/// device offers the counterpart, and the capability is not switched off for it.
pub fn allowed(own: &[Capability], peer: &[Capability], disabled: &[String], cap: &str, mine: CapabilityRole) -> bool {
    let offers = |list: &[Capability], role| list.iter().any(|c| c.id == cap && c.has_role(role));
    !disabled.iter().any(|d| d == cap) && offers(own, mine) && offers(peer, counterpart(mine))
}

/// Why a device cannot be used for a capability right now, for command errors.
fn refusal(own: &[Capability], peer: &[Capability], disabled: &[String], cap: &str, mine: CapabilityRole) -> Option<CoreError> {
    if disabled.iter().any(|d| d == cap) {
        return Some(CoreError::Failed(format!("'{cap}' is switched off for that device")));
    }
    if !own.iter().any(|c| c.id == cap && c.has_role(mine)) {
        return Some(CoreError::Failed(format!("this device does not offer '{cap}' as {}", mine.as_str())));
    }
    if !peer.iter().any(|c| c.id == cap && c.has_role(counterpart(mine))) {
        return Some(CoreError::Failed(format!(
            "that device does not support '{cap}' (it may run an older AxiHub version)"
        )));
    }
    None
}

impl Inner {
    /// What this device offers now.
    pub fn own_caps(&self) -> Vec<Capability> {
        self.own_caps.read().unwrap().clone()
    }

    /// Whether this device offers `role` for `cap` now.
    pub fn offers(&self, cap: &str, role: CapabilityRole) -> bool {
        self.own_caps.read().unwrap().iter().any(|c| c.id == cap && c.has_role(role))
    }

    /// Recomputes what this device offers (storage depends on its provider); when it changed,
    /// tells the shell (`self_changed`) and every connected device (a new hello).
    pub fn refresh_own_caps(self: &Arc<Self>) {
        let now = own_capabilities(&self.config, self.storage_available());
        let changed = {
            let mut caps = self.own_caps.write().unwrap();
            let changed = *caps != now;
            *caps = now;
            changed
        };
        if changed {
            self.ev.info(format!("[caps] storage is {} offered", if self.offers(STORAGE, CapabilityRole::Source) { "now" } else { "no longer" }));
            self.emit_self();
            let inner = self.clone();
            self.rt.spawn(async move { inner.send_hello_to_all().await });
        }
    }

    /// Whether this device may act as `mine` for `cap` towards `peer` (see `allowed`).
    pub fn cap_allowed(&self, peer: &EndpointId, cap: &str, mine: CapabilityRole) -> bool {
        let trust = self.trust.lock().unwrap();
        match trust.get(&peer.to_string()) {
            Some(d) => allowed(&self.own_caps.read().unwrap(), &d.capabilities, &d.disabled_capabilities, cap, mine),
            None => false,
        }
    }

    /// Live sessions to every device this device may act as `mine` towards for `cap`.
    pub fn sessions_for(&self, cap: &str, mine: CapabilityRole) -> Vec<Arc<Session>> {
        self.live_sessions().into_iter().filter(|s| self.cap_allowed(&s.peer, cap, mine)).collect()
    }

    /// The live session to one device for a command: `NotFound` if it is not paired, `Failed`
    /// if the capability is off or unsupported, `Unreachable` if it is not connected.
    pub fn session_for(&self, device_id: &str, cap: &str, mine: CapabilityRole) -> Result<Arc<Session>> {
        let id = parse_id(device_id)?;
        {
            let trust = self.trust.lock().unwrap();
            let d = trust.get(&id.to_string()).ok_or_else(|| CoreError::not_found("that device is not paired"))?;
            if let Some(e) = refusal(&self.own_caps(), &d.capabilities, &d.disabled_capabilities, cap, mine) {
                return Err(e);
            }
        }
        self.live_session(&id).ok_or_else(|| CoreError::Unreachable("that device is not connected".into()))
    }

    /// Hands a capability's control message to its module. Messages of a capability the other
    /// device did not announce are dropped here; each module then checks the role and the
    /// per-device switch (`cap_allowed`), so it can answer politely where that helps (a file
    /// offer to a device that switched files off is declined, not left waiting).
    pub async fn route(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let cap = m.ty.split('.').next().unwrap_or("");
        let known = {
            let trust = self.trust.lock().unwrap();
            trust.get(&s.peer.to_string()).is_some_and(|d| d.capabilities.iter().any(|c| c.id == cap))
        };
        if !known {
            self.ev.debug(format!("[{}] ignoring {} (capability not offered)", short(&s.peer), m.ty));
            return;
        }
        match cap {
            CLIPBOARD => self.clipboard_message(s, m).await,
            NOTIFICATIONS => self.notification_message(s, m).await,
            FILES => self.files_message(s, m).await,
            LINK | RING => self.link_ring_message(s, m),
            SMS => self.sms_message(s, m).await,
            CALLS => self.calls_message(s, m).await,
            MEDIA => self.media_message(s, m).await,
            SCREEN => self.screen_message(s, m).await,
            _ => self.ev.debug(format!("[{}] ignoring {}", short(&s.peer), m.ty)),
        }
    }

    /// Everything a capability does when a session to a device becomes ready: deliver what
    /// waited for it and catch up. Only for the session that won the tie-break.
    pub fn on_session_ready(self: &Arc<Self>, s: &Arc<Session>) {
        let is_current = self.live_session(&s.peer).is_some_and(|x| Arc::ptr_eq(&x, s));
        if !is_current {
            return;
        }
        let inner = self.clone();
        let s = s.clone();
        self.rt.spawn(async move {
            // What this device holds as a source goes out first (current calls, what plays), so
            // a sink sees a ringing phone at once; backfills follow.
            inner.calls_on_ready(&s).await;
            inner.media_on_ready(&s).await;
            inner.sms_on_ready_source(&s).await;
            inner.files_on_ready(&s);
            inner.notifications_on_ready(&s).await;
            inner.sms_on_ready_sink(&s).await;
            inner.calls_log_on_ready(&s).await;
            inner.screen_on_ready(&s).await;
        });
    }

    /// Everything a capability does when the last session to a device ends: state that only
    /// lives while connected (calls in progress, what plays) is dropped and views are told.
    pub fn on_peer_lost(&self, peer: &EndpointId) {
        self.ring_peer_lost(peer);
        self.calls_peer_lost(peer);
        self.media_peer_lost(peer);
        self.screen_peer_lost(peer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CapabilityRole::{Sink, Source};

    fn cap(id: &str, roles: &[CapabilityRole]) -> Capability {
        Capability { id: id.into(), roles: roles.to_vec(), version: 1 }
    }

    fn config(phone: bool) -> HubConfig {
        let mut c = HubConfig::new("x", crate::types::DeviceType::Desktop);
        c.notification_source = phone;
        c.sms_source = phone;
        c.calls_source = phone;
        c.media_source = true;
        c
    }

    #[test]
    fn roles_and_switches_decide_both_directions() {
        let phone = own_capabilities(&config(true), true);
        let pc = own_capabilities(&config(false), false);
        // The phone sends notifications to the PC; the PC does not send its own.
        assert!(allowed(&phone, &pc, &[], NOTIFICATIONS, Source));
        assert!(allowed(&pc, &phone, &[], NOTIFICATIONS, Sink));
        assert!(!allowed(&pc, &phone, &[], NOTIFICATIONS, Source));
        assert!(!allowed(&phone, &pc, &[], NOTIFICATIONS, Sink));
        // Clipboard both ways.
        assert!(allowed(&phone, &pc, &[], CLIPBOARD, Source) && allowed(&phone, &pc, &[], CLIPBOARD, Sink));
        // Switched off for that device: neither direction.
        let off = vec![CLIPBOARD.to_string()];
        assert!(!allowed(&phone, &pc, &off, CLIPBOARD, Source));
        assert!(!allowed(&phone, &pc, &off, CLIPBOARD, Sink));
        assert!(allowed(&phone, &pc, &off, FILES, Source), "only the switched-off capability is affected");
        // SMS and calls flow from the phone only; media both ways when both report.
        for c in [SMS, CALLS] {
            assert!(allowed(&phone, &pc, &[], c, Source) && allowed(&pc, &phone, &[], c, Sink));
            assert!(!allowed(&pc, &phone, &[], c, Source), "the PC has no phone line");
        }
        assert!(allowed(&pc, &phone, &[], MEDIA, Source) && allowed(&pc, &phone, &[], MEDIA, Sink));
        // A 0.4.0 peer announces the phase 2 capabilities only: none of phase 3 goes to it.
        let v4: Vec<Capability> = phone.iter().filter(|c| ![SMS, CALLS, MEDIA].contains(&c.id.as_str())).cloned().collect();
        for c in [SMS, CALLS, MEDIA] {
            assert!(!allowed(&pc, &v4, &[], c, Source) && !allowed(&pc, &v4, &[], c, Sink), "{c} is never sent to 0.4.0");
        }
        assert!(allowed(&pc, &v4, &[], NOTIFICATIONS, Sink), "phase 2 still works with it");
        // A phase 1 peer (core 0.2.1) announces only status.
        let old = vec![cap(STATUS, &[Source, Sink])];
        for c in [CLIPBOARD, NOTIFICATIONS, FILES, LINK, RING, SMS, CALLS, MEDIA] {
            assert!(!allowed(&pc, &old, &[], c, Source), "{c} is never sent to a phase 1 peer");
            assert!(!allowed(&pc, &old, &[], c, Sink));
        }
        assert!(allowed(&pc, &old, &[], STATUS, Source));
        assert!(refusal(&pc, &old, &[], FILES, Source).unwrap().to_string().contains("does not support"));
        assert!(refusal(&pc, &phone, &off, CLIPBOARD, Source).unwrap().to_string().contains("switched off"));
        assert!(refusal(&pc, &phone, &[], FILES, Source).is_none());
    }
}
