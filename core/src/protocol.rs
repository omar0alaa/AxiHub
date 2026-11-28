//! The wire protocol (`docs/04-protocol.md`): ALPN `axihub/0`, one control stream per
//! connection carrying JSON messages with a 4-byte big-endian length prefix.
//!
//! Wire-compatible with spikes S1 and S2: same envelope, same `hub.*` and `pair.*` messages and
//! the same pairing derivations. New in this core: `pair.revoke`, `status.update`, close code 3
//! and a non-empty capability list in `hub.hello`; in 0.6.0 the optional `model` (hello) and
//! `wifi_name` (status) fields. Peers ignore what they do not know.

use std::time::Duration;

use anyhow::{Result, bail};
use iroh::endpoint::{ReadExactError, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::{Capability, CapabilityRole, DeviceStatus, NetworkKind};

pub const ALPN: &[u8] = b"axihub/0";
pub const PROTOCOL_VERSION: u32 = 0;
const MAX_MESSAGE: usize = 1 << 20;

/// Message types.
pub mod msg {
    pub const HELLO: &str = "hub.hello";
    pub const PING: &str = "hub.ping";
    pub const PONG: &str = "hub.pong";
    pub const PAIR_REQUEST: &str = "pair.request";
    pub const PAIR_COMMIT: &str = "pair.commit";
    pub const PAIR_NONCE: &str = "pair.nonce";
    pub const PAIR_CONFIRM: &str = "pair.confirm";
    pub const PAIR_RESULT: &str = "pair.result";
    pub const PAIR_REJECT: &str = "pair.reject";
    pub const PAIR_REVOKE: &str = "pair.revoke";
    pub const STATUS_UPDATE: &str = "status.update";

    // ---- phase 2, control stream ----
    pub const CLIPBOARD_UPDATE: &str = "clipboard.update";
    pub const NOTIF_POSTED: &str = "notifications.posted";
    pub const NOTIF_REMOVED: &str = "notifications.removed";
    pub const NOTIF_DISMISS: &str = "notifications.dismiss";
    pub const NOTIF_ACTION: &str = "notifications.action";
    pub const NOTIF_POLICY: &str = "notifications.policy";
    pub const FILES_OFFER: &str = "files.offer";
    pub const FILES_ACCEPT: &str = "files.accept";
    pub const FILES_DECLINE: &str = "files.decline";
    pub const FILES_CANCEL: &str = "files.cancel";
    pub const FILES_DONE: &str = "files.done";
    pub const LINK_SEND: &str = "link.send";
    pub const RING_START: &str = "ring.start";
    pub const RING_STOP: &str = "ring.stop";
    pub const RING_ENDED: &str = "ring.ended";

    // ---- phase 2, data streams (first message on a stream the requester opens) ----
    pub const CLIPBOARD_DATA: &str = "clipboard.data";
    pub const NOTIF_ICON: &str = "notifications.icon";
    pub const HISTORY_FETCH: &str = "history.fetch";
    pub const FILES_GET: &str = "files.get";
    /// Answers on a data stream: `stream.ok` then the content, or `stream.error`.
    pub const STREAM_OK: &str = "stream.ok";
    pub const STREAM_ERROR: &str = "stream.error";
    /// Frames of a `history.fetch` answer.
    pub const HISTORY_ITEMS: &str = "history.items";
    pub const HISTORY_END: &str = "history.end";

    // ---- phase 3 (core 0.6.0), control stream ----
    /// Source to sinks: its notification app list or modes changed.
    pub const NOTIF_APPS_CHANGED: &str = "notifications.apps_changed";
    pub const SMS_CHANGED: &str = "sms.changed";
    pub const SMS_INFO: &str = "sms.info";
    pub const SMS_SEND: &str = "sms.send";
    pub const SMS_SEND_STATE: &str = "sms.send_state";
    pub const SMS_MARK_READ: &str = "sms.mark_read";
    pub const CALLS_STATE: &str = "calls.state";
    pub const CALLS_INFO: &str = "calls.info";
    pub const CALLS_LOG: &str = "calls.log";
    pub const CALLS_ACTION: &str = "calls.action";
    pub const CALLS_DIAL: &str = "calls.dial";
    pub const CALLS_RESULT: &str = "calls.result";
    pub const MEDIA_STATE: &str = "media.state";
    pub const MEDIA_COMMAND: &str = "media.command";
    pub const MEDIA_VOLUME: &str = "media.volume";

    // ---- phase 3, data streams ----
    /// A source's notification apps, asked for by a sink.
    pub const NOTIF_APPS: &str = "notifications.apps";
    /// A sink asks a source to change an app's mode.
    pub const NOTIF_SET_MODE: &str = "notifications.set_mode";
    pub const MEDIA_ART: &str = "media.art";
    pub const STORAGE_ROOTS: &str = "storage.roots";
    pub const STORAGE_LIST: &str = "storage.list";
    pub const STORAGE_THUMB: &str = "storage.thumb";
    pub const STORAGE_GET: &str = "storage.get";
    pub const STORAGE_EXPAND: &str = "storage.expand";
    /// Frames of a `storage.expand` answer.
    pub const STORAGE_ITEMS: &str = "storage.items";
    pub const STORAGE_END: &str = "storage.end";
    /// The viewer opens one per screen session; the source writes the packets on it.
    pub const SCREEN_STREAM: &str = "screen.stream";

    // ---- phase 3 part B, control stream ----
    pub const SCREEN_START: &str = "screen.start";
    pub const SCREEN_STATE: &str = "screen.state";
    pub const SCREEN_STOP: &str = "screen.stop";
    pub const SCREEN_INPUT: &str = "screen.input";
    pub const SCREEN_KEYFRAME: &str = "screen.keyframe";
}

/// QUIC application close codes.
pub mod close {
    pub const OK: u32 = 0;
    pub const NOT_PAIRED: u32 = 1;
    pub const PAIRING_FAILED: u32 = 2;
    /// This connection lost the tie-break against another one between the same two devices.
    pub const DUPLICATE: u32 = 3;
}

/// Reasons sent in `pair.reject`.
pub mod reject {
    pub const NOT_ACCEPTING: &str = "not accepting pairing requests";
    pub const RATE_LIMITED: &str = "rate limited";
    pub const BUSY: &str = "too many pairing requests";
    pub const DECLINED: &str = "declined by user";
    pub const NO_OFFER: &str = "no active pairing offer";
    pub const OFFER_EXPIRED: &str = "pairing offer expired";
    pub const BAD_PROOF: &str = "bad proof";
    pub const UNKNOWN_METHOD: &str = "unknown method";
    pub const EXPIRED: &str = "pairing session expired";
    pub const CANCELLED: &str = "cancelled by user";
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Envelope {
    pub v: u32,
    pub id: u64,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub re: Option<u64>,
    #[serde(default)]
    pub body: Value,
}

impl Envelope {
    pub fn str(&self, key: &str) -> &str {
        self.body.get(key).and_then(Value::as_str).unwrap_or("")
    }

    pub fn bool(&self, key: &str) -> bool {
        self.body.get(key).and_then(Value::as_bool).unwrap_or(false)
    }
}

pub struct Writer {
    send: SendStream,
    next_id: u64,
}

impl Writer {
    pub fn new(send: SendStream) -> Self {
        Writer { send, next_id: 1 }
    }

    /// The id the next `send` will use.
    pub fn peek_id(&self) -> u64 {
        self.next_id
    }

    pub async fn send(&mut self, ty: &str, body: Value, re: Option<u64>) -> Result<u64> {
        let id = self.next_id;
        self.next_id += 1;
        let env = Envelope { v: PROTOCOL_VERSION, id, ty: ty.into(), re, body };
        let json = serde_json::to_vec(&env)?;
        let mut frame = (json.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&json);
        self.send.write_all(&frame).await?;
        tracing::trace!(">> {}", String::from_utf8_lossy(&json));
        Ok(id)
    }

    /// Finishes our side of the stream and waits (briefly) until the peer has acknowledged all
    /// of it. Closing the connection before that can lose messages still in flight (spike S1).
    pub async fn finish(&mut self) {
        if self.send.finish().is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(2), self.send.stopped()).await;
        }
    }

    /// Finishes our side without waiting for the acknowledgement (data streams, where the
    /// connection stays open).
    pub fn finish_now(&mut self) {
        let _ = self.send.finish();
    }

    /// The underlying stream, for raw bytes after a header (data streams).
    pub fn stream(&mut self) -> &mut SendStream {
        &mut self.send
    }
}

pub struct Reader {
    recv: RecvStream,
}

impl Reader {
    pub fn new(recv: RecvStream) -> Self {
        Reader { recv }
    }

    /// The underlying stream, for raw bytes after a header (data streams). The reader never
    /// reads ahead of the frame it returns, so nothing is lost.
    pub fn stream(&mut self) -> &mut RecvStream {
        &mut self.recv
    }

    /// Returns `None` when the peer finished the stream cleanly between messages.
    /// Not cancel-safe: do not drop a pending call and call again.
    pub async fn recv(&mut self) -> Result<Option<Envelope>> {
        let mut len = [0u8; 4];
        match self.recv.read_exact(&mut len).await {
            Ok(()) => {}
            Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let len = u32::from_be_bytes(len) as usize;
        if len > MAX_MESSAGE {
            bail!("message too large: {len} bytes");
        }
        let mut buf = vec![0u8; len];
        self.recv.read_exact(&mut buf).await?;
        tracing::trace!("<< {}", String::from_utf8_lossy(&buf));
        Ok(Some(serde_json::from_slice(&buf)?))
    }

    /// Receives the next message and requires type `ty`. A `pair.reject` becomes `Rejected`.
    pub async fn expect(&mut self, ty: &str) -> Result<Envelope> {
        let Some(msg) = self.recv().await? else { bail!("the other device closed the stream (expected {ty})") };
        if msg.ty == ty {
            Ok(msg)
        } else if msg.ty == msg::PAIR_REJECT {
            Err(Rejected(msg.str("reason").to_string()).into())
        } else {
            bail!("expected {ty}, got {}", msg.ty)
        }
    }
}

/// The other device sent `pair.reject` with this reason.
#[derive(Debug, thiserror::Error)]
#[error("the other device refused: {0}")]
pub struct Rejected(pub String);

// ---------- message bodies ----------

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct HelloBody {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub device_type: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub capabilities: Vec<WireCapability>,
    /// The device's model (0.6.0); left out when unknown. Older cores ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// A capability as it travels in `hub.hello`: the version field is `v` on the wire.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct WireCapability {
    pub id: String,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default = "one")]
    pub v: u32,
}

fn one() -> u32 {
    1
}

impl From<&Capability> for WireCapability {
    fn from(c: &Capability) -> Self {
        WireCapability { id: c.id.clone(), roles: c.roles.iter().map(|r| r.as_str().to_string()).collect(), v: c.version }
    }
}

impl WireCapability {
    /// Unknown role names are dropped.
    pub fn to_capability(&self) -> Capability {
        Capability {
            id: self.id.clone(),
            roles: self.roles.iter().filter_map(|r| CapabilityRole::parse(r)).collect(),
            version: self.v,
        }
    }
}

/// `status.update`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct StatusBody {
    #[serde(default)]
    pub battery_percent: Option<u8>,
    #[serde(default)]
    pub charging: Option<bool>,
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default)]
    pub updated_at: u64,
    /// 0.6.0; left out when unknown. Older cores ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi_name: Option<String>,
}

/// The longest Wi-Fi name accepted (an SSID is at most 32 bytes; some platforms quote it).
pub const MAX_WIFI_NAME: usize = 64;

impl From<&DeviceStatus> for StatusBody {
    fn from(s: &DeviceStatus) -> Self {
        StatusBody {
            battery_percent: s.battery_percent,
            charging: s.charging,
            network: s.network.map(|n| n.as_str().to_string()),
            updated_at: s.updated_at,
            wifi_name: s.wifi_name.clone(),
        }
    }
}

impl StatusBody {
    /// `received_at` replaces a missing or future timestamp (clocks differ between devices).
    pub fn to_status(&self, received_at: u64) -> DeviceStatus {
        let updated_at = if self.updated_at == 0 || self.updated_at > received_at { received_at } else { self.updated_at };
        DeviceStatus {
            battery_percent: self.battery_percent.map(|b| b.min(100)),
            charging: self.charging,
            network: self.network.as_deref().and_then(NetworkKind::parse),
            updated_at,
            wifi_name: self
                .wifi_name
                .as_deref()
                .filter(|w| !w.is_empty() && w.len() <= MAX_WIFI_NAME && !w.chars().any(char::is_control))
                .map(str::to_string),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_from_a_spike_peer_parses() {
        // What the S2 test app 0.1.1 sends.
        let v = serde_json::json!({"name": "Pixel phone", "device_type": "phone", "platform": "android",
                                   "app_version": "0.1.1", "capabilities": []});
        let h: HelloBody = serde_json::from_value(v).unwrap();
        assert_eq!(h.platform, "android");
        assert!(h.capabilities.is_empty());
        // A minimal or future hello.
        let h: HelloBody = serde_json::from_value(serde_json::json!({"name": "x", "extra": 1,
            "capabilities": [{"id": "status", "roles": ["source", "warp"]}]})).unwrap();
        let c = h.capabilities[0].to_capability();
        assert_eq!(c.version, 1);
        assert_eq!(c.roles, vec![CapabilityRole::Source]);
        assert_eq!(h.model, None);
        // The 0.6.0 model field; left out of the JSON when unknown, so 0.4.0 sees what it saw.
        let h: HelloBody = serde_json::from_value(serde_json::json!({"name": "x", "model": "Pixel phone"})).unwrap();
        assert_eq!(h.model.as_deref(), Some("Pixel phone"));
        let v = serde_json::to_value(HelloBody { model: None, ..h }).unwrap();
        assert!(v.get("model").is_none());
    }

    #[test]
    fn status_body_roundtrip() {
        let s = DeviceStatus {
            battery_percent: Some(80),
            charging: Some(false),
            network: Some(NetworkKind::Wifi),
            updated_at: 10,
            wifi_name: Some("Home network".into()),
        };
        let b = StatusBody::from(&s);
        assert_eq!(serde_json::to_value(&b).unwrap()["network"], "wifi");
        assert_eq!(b.to_status(20), s);
        // A peer clock ahead of ours is clamped.
        let ahead = StatusBody { updated_at: 99, ..b.clone() };
        assert_eq!(ahead.to_status(20).updated_at, 20);
        // An older core's update (no wifi_name) and a bad name read as unknown.
        let old: StatusBody = serde_json::from_value(serde_json::json!({"battery_percent": 5, "network": "wifi", "updated_at": 1})).unwrap();
        assert_eq!(old.to_status(20).wifi_name, None);
        let bad = StatusBody { wifi_name: Some("x".repeat(MAX_WIFI_NAME + 1)), ..b.clone() };
        assert_eq!(bad.to_status(20).wifi_name, None);
        let none = StatusBody { wifi_name: None, ..b };
        assert!(serde_json::to_value(&none).unwrap().get("wifi_name").is_none(), "left out when unknown");
    }
}
