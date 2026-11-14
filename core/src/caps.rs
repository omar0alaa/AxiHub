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
    types::{Capability, CapabilityRole},
};

pub const STATUS: &str = "status";
pub const CLIPBOARD: &str = "clipboard";
pub const NOTIFICATIONS: &str = "notifications";
pub const FILES: &str = "files";
pub const LINK: &str = "link";
pub const RING: &str = "ring";

/// Version of each capability's messages, announced in the hello.
pub const CLIPBOARD_VERSION: u32 = 1;
pub const NOTIFICATIONS_VERSION: u32 = 1;
pub const FILES_VERSION: u32 = 1;
pub const LINK_VERSION: u32 = 1;
pub const RING_VERSION: u32 = 1;

/// What this device offers in its hello. Everything is offered both ways except the
/// notifications source role, which only a shell that reads the platform's notifications can
/// fill (`HubConfig.notification_source`).
pub fn own_capabilities(notification_source: bool) -> Vec<Capability> {
    use CapabilityRole::{Sink, Source};
    let both = || vec![Source, Sink];
    let cap = |id: &str, roles: Vec<CapabilityRole>, version: u32| Capability { id: id.into(), roles, version };
    vec![
        cap(STATUS, both(), crate::status::CAPABILITY_VERSION),
        cap(CLIPBOARD, both(), CLIPBOARD_VERSION),
        cap(NOTIFICATIONS, if notification_source { both() } else { vec![Sink] }, NOTIFICATIONS_VERSION),
        cap(FILES, both(), FILES_VERSION),
        cap(LINK, both(), LINK_VERSION),
        cap(RING, both(), RING_VERSION),
    ]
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
    /// Whether this device may act as `mine` for `cap` towards `peer` (see `allowed`).
    pub fn cap_allowed(&self, peer: &EndpointId, cap: &str, mine: CapabilityRole) -> bool {
        let trust = self.trust.lock().unwrap();
        match trust.get(&peer.to_string()) {
            Some(d) => allowed(&self.own_caps, &d.capabilities, &d.disabled_capabilities, cap, mine),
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
            if let Some(e) = refusal(&self.own_caps, &d.capabilities, &d.disabled_capabilities, cap, mine) {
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
            inner.notifications_on_ready(&s).await;
            inner.files_on_ready(&s);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CapabilityRole::{Sink, Source};

    fn cap(id: &str, roles: &[CapabilityRole]) -> Capability {
        Capability { id: id.into(), roles: roles.to_vec(), version: 1 }
    }

    #[test]
    fn roles_and_switches_decide_both_directions() {
        let phone = own_capabilities(true);
        let pc = own_capabilities(false);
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
        // A phase 1 peer (core 0.2.1) announces only status.
        let old = vec![cap(STATUS, &[Source, Sink])];
        for c in [CLIPBOARD, NOTIFICATIONS, FILES, LINK, RING] {
            assert!(!allowed(&pc, &old, &[], c, Source), "{c} is never sent to a phase 1 peer");
            assert!(!allowed(&pc, &old, &[], c, Sink));
        }
        assert!(allowed(&pc, &old, &[], STATUS, Source));
        assert!(refusal(&pc, &old, &[], FILES, Source).unwrap().to_string().contains("does not support"));
        assert!(refusal(&pc, &phone, &off, CLIPBOARD, Source).unwrap().to_string().contains("switched off"));
        assert!(refusal(&pc, &phone, &[], FILES, Source).is_none());
    }
}
