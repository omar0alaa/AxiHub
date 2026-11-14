//! The clipboard on Linux: not built yet. This module keeps the same interface as `windows.rs`
//! so the rest of the shell does not change when it is.
//!
//! The plan (docs/05-features.md, "Shared clipboard"):
//!
//! - **Wayland, KDE and wlroots:** `ext-data-control-v1` (or the older
//!   `zwlr-data-control-unstable-v1`) through `wayland-client`: a data-control device on the seat
//!   gives a `selection` event for every change without focus, and can set the selection. The
//!   `wl-clipboard-rs` crate implements this protocol.
//! - **X11:** XFixes `SelectionNotify` events on `CLIPBOARD` for changes; read and write by taking
//!   the selection with a hidden window (`x11rb`).
//! - **GNOME on Wayland:** no data-control protocol; only the manual send (a hotkey), and writes
//!   while the window has focus.
//! - **Private content:** the MIME type `x-kde-passwordManagerHint` with `secret`
//!   ([`super::sensitive::KDE_PASSWORD_HINT`]); **own writes:** offer the
//!   [`super::sensitive::OWN_MARKER`] MIME type next to the content.

use super::{ChangeHandler, ClipboardChange, ClipboardError, LocalContent};
use crate::platform::Unsupported;

const WHAT: &str = "Clipboard sync";

pub struct Watcher;

impl Watcher {
    pub fn start(_handler: ChangeHandler) -> Result<Self, ClipboardError> {
        Err(Unsupported(WHAT).into())
    }

    pub fn stop(self) {}
}

pub fn read() -> Result<ClipboardChange, ClipboardError> {
    Err(Unsupported(WHAT).into())
}

pub fn write(_content: &LocalContent) -> Result<(), ClipboardError> {
    Err(Unsupported(WHAT).into())
}
