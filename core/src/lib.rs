//! AxiHub core: identity, local discovery, pairing, the connection manager, the hello and
//! capability exchange, settings and logs (phase 1), and the phase 2 capabilities: clipboard,
//! notifications with history, files and links, and ring, and the phase 3 ones (core 0.6.0): SMS
//! with history, calls, media, network health, the per-device clipboard and the activity record.
//!
//! Two front doors over one implementation and one set of types (`types`):
//! - `Hub`: the async Rust API, for the desktop shell and the CLI.
//! - `ffi::AxiHub`: the UniFFI object for Android (blocking calls, events through a callback).
//!
//! See `core/README.md` for the API, the events, threading and how a shell embeds the core.

#[cfg(target_os = "android")]
mod android;
mod activity;
mod browse;
mod calls;
pub mod caps;
mod clipboard;
mod conn;
mod discovery;
mod error;
mod events;
pub mod ffi;
pub mod files;
mod health;
mod history;
mod hub;
mod link_ring;
mod media;
mod net;
mod notifications;
mod pairing;
mod protocol;
mod screen;
mod sms;
pub mod status;
mod storage;
mod streams;
mod synced;
mod time;
pub mod types;

pub use error::{CoreError, Result};
pub use ffi::{AxiHub, HubListener, core_version};
pub use discovery::{DiscoveryStatus, SelfCheck};
pub use browse::{DirStorageProvider, StorageProvider};
pub use files::{DirTransferWriter, FileAccessError, TransferItemObserver, TransferSource, TransferWriter};
pub use screen::{ScreenPacketSink, ScreenSourceHandler};
pub use hub::{Hub, StartOptions, Timing};
pub use iroh_mdns_address_lookup::MdnsStats;
pub use status::{NoStatusProvider, StatusProvider, SystemStatusProvider};
#[cfg(windows)]
pub use storage::secret_store::DpapiSecretStore;
pub use storage::secret_store::{PlainFileSecretStore, SecretStore, SecretStoreError, default_secret_store};
pub use types::*;

/// Protocol constants other crates may want to show or check.
pub mod wire {
    pub use crate::net::MDNS_SERVICE;
    pub use crate::protocol::ALPN;
    pub use crate::conn::tiebreak::{HIGHER_ID_DIAL_DELAY, SIMULTANEOUS_WINDOW};
}

/// Formats a log entry as one line: `2026-11-13 19:07:01.123Z info  message`.
pub fn format_log_line(entry: &LogEntry) -> String {
    events::format_line(entry)
}

uniffi::setup_scaffolding!();
