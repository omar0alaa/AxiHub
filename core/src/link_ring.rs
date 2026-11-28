//! The `link` and `ring` capabilities.
//!
//! - `link.send {text}`: a URL or a short text (at most 64 KiB). The receiver's shell opens it or
//!   shows it, by `FileSettings.open_links`.
//! - Ring roles: the **source** asks another device to ring (`ring`, `stop_ring`); the **sink**
//!   rings. Every device offers both.
//! - `ring.start {}` / `ring.stop {}` (source to sink): the sink's shell rings loudly
//!   (`ring_requested`) until stopped locally or by `ring.stop` (`ring_stopped`).
//! - `ring.ended {}` (sink to source): the sink's shell stopped ringing locally and called
//!   `ring_ended`. The source reports `ring_state_changed {device_id, ringing}`: true when its
//!   request went out, false on `stop_ring`, on `ring.ended`, and when the connection to that
//!   device is lost (then the core no longer knows; the device may still ring).

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use iroh::EndpointId;
use serde_json::json;

use crate::{
    caps::{LINK, RING},
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    types::*,
};

pub const MAX_LINK_BYTES: usize = 64 * 1024;

/// Who rings because of whom.
#[derive(Default)]
pub(crate) struct RingTracker {
    /// Devices this one asked to ring (this device as source).
    ringing: HashSet<EndpointId>,
    /// Devices that asked this one to ring (this device as sink).
    asked_by: HashSet<EndpointId>,
}

pub(crate) type Rings = Mutex<RingTracker>;

impl Inner {
    pub async fn send_link(&self, device_id: &str, text: &str) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            return Err(CoreError::invalid("the link is empty"));
        }
        if text.len() > MAX_LINK_BYTES {
            return Err(CoreError::invalid(format!("a link or text may be at most {MAX_LINK_BYTES} bytes")));
        }
        let s = self.session_for(device_id, LINK, CapabilityRole::Source)?;
        s.send(msg::LINK_SEND, json!({ "text": text })).await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        self.ev.info(format!("[link] sent {} bytes to {}", text.len(), short(&s.peer)));
        self.record_activity("link_sent", Some(&s.peer), &[("size", text.len().to_string())]);
        Ok(())
    }

    /// `ring` (`start`) and `stop_ring`, as the source.
    pub async fn ring(&self, device_id: &str, start: bool) -> Result<()> {
        let s = self.session_for(device_id, RING, CapabilityRole::Source)?;
        let ty = if start { msg::RING_START } else { msg::RING_STOP };
        s.send(ty, json!({})).await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        self.ev.info(format!("[ring] {} {}", if start { "ringing" } else { "stopped ringing" }, short(&s.peer)));
        if start {
            self.record_activity("ring_sent", Some(&s.peer), &[]);
        }
        {
            let mut r = self.rings.lock().unwrap();
            if start {
                r.ringing.insert(s.peer);
            } else {
                r.ringing.remove(&s.peer);
            }
        }
        self.ev.emit(HubEvent::RingStateChanged(RingState { device_id: s.peer.to_string(), ringing: start }));
        Ok(())
    }

    /// The sink's shell stopped ringing locally: tell the device that asked (one, or all when
    /// `None`), so it can show that it stopped.
    pub async fn ring_ended(&self, device_id: Option<&str>) -> Result<()> {
        let which: Vec<EndpointId> = {
            let mut r = self.rings.lock().unwrap();
            match device_id {
                Some(d) => {
                    let id = parse_id(d)?;
                    if r.asked_by.remove(&id) { vec![id] } else { vec![] }
                }
                None => r.asked_by.drain().collect(),
            }
        };
        for id in which {
            if let Some(s) = self.live_session(&id)
                && self.cap_allowed(&id, RING, CapabilityRole::Sink)
            {
                let _ = s.send(msg::RING_ENDED, json!({})).await;
            }
        }
        Ok(())
    }

    /// The connection to a device ended: a ring this device asked for is no longer known.
    pub fn ring_peer_lost(&self, peer: &EndpointId) {
        if self.rings.lock().unwrap().ringing.remove(peer) {
            self.ev.emit(HubEvent::RingStateChanged(RingState { device_id: peer.to_string(), ringing: false }));
        }
    }

    pub fn link_ring_message(&self, s: &Arc<Session>, m: Envelope) {
        let from = s.peer.to_string();
        let tag = short(&s.peer);
        match m.ty.as_str() {
            msg::LINK_SEND => {
                if !self.cap_allowed(&s.peer, LINK, CapabilityRole::Sink) {
                    return;
                }
                let text = m.str("text").trim().to_string();
                if text.is_empty() || text.len() > MAX_LINK_BYTES {
                    return;
                }
                self.ev.info(format!("[link] received {} bytes from {tag}", text.len()));
                self.record_activity("link_received", Some(&s.peer), &[("size", text.len().to_string())]);
                self.ev.emit(HubEvent::LinkReceived(LinkReceived { from, text }));
            }
            msg::RING_START | msg::RING_STOP => {
                if !self.cap_allowed(&s.peer, RING, CapabilityRole::Sink) {
                    return;
                }
                if m.ty == msg::RING_START {
                    self.rings.lock().unwrap().asked_by.insert(s.peer);
                    self.ev.info(format!("[ring] {tag} asks this device to ring"));
                    self.record_activity("ring_received", Some(&s.peer), &[]);
                    self.ev.emit(HubEvent::RingRequested(DeviceRef { from }));
                } else {
                    self.rings.lock().unwrap().asked_by.remove(&s.peer);
                    self.ev.info(format!("[ring] {tag} stopped the ringing"));
                    self.ev.emit(HubEvent::RingStopped(DeviceRef { from }));
                }
            }
            msg::RING_ENDED => {
                if !self.cap_allowed(&s.peer, RING, CapabilityRole::Source) {
                    return;
                }
                self.rings.lock().unwrap().ringing.remove(&s.peer);
                self.ev.info(format!("[ring] {tag} stopped ringing"));
                self.ev.emit(HubEvent::RingStateChanged(RingState { device_id: from, ringing: false }));
            }
            other => self.ev.debug(format!("[{tag}] ignoring {other}")),
        }
    }
}
