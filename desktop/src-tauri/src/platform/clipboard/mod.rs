//! The local clipboard: watch it, read it, write to it.
//!
//! - [`ClipboardWatcher::start`] calls a handler for every change made by another program. Changes
//!   this module wrote itself (received content being applied) are recognised and not reported,
//!   so received content is never announced again.
//! - Content its source marked as private (password managers set clipboard formats for this, see
//!   [`sensitive`]) is reported with `sensitive: true` and **without** its content: it is never read.
//! - Text and images. Images are handed out as PNG whatever format the source used.
//!
//! The OS-specific half is `windows.rs` (implemented) or `linux.rs` (a stub for now, with the plan
//! for X11 selection events and Wayland `ext-data-control-v1`).

pub mod dib;
pub mod sensitive;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as imp;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
use self::linux as imp;

use super::fnv1a64;

/// Raw image data larger than this is not read from the clipboard at all (an 8K screenshot is
/// about 130 MB as a bitmap). The core applies the user's own, smaller limit on top.
pub const MAX_RAW_IMAGE_BYTES: usize = 160 * 1024 * 1024;

/// Clipboard content as this computer holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalContent {
    Text(String),
    /// Always PNG, whatever the source program put on the clipboard.
    Image { png: Vec<u8>, width: u32, height: u32 },
}

impl LocalContent {
    /// `"text"` or `"image"`, as the contract's `ClipboardContent.kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            LocalContent::Text(_) => "text",
            LocalContent::Image { .. } => "image",
        }
    }

    pub fn mime(&self) -> &'static str {
        match self {
            LocalContent::Text(_) => "text/plain",
            LocalContent::Image { .. } => "image/png",
        }
    }

    /// Bytes: UTF-8 length for text, PNG size for images.
    pub fn size(&self) -> usize {
        match self {
            LocalContent::Text(s) => s.len(),
            LocalContent::Image { png, .. } => png.len(),
        }
    }

    /// A stable hash of the content, to recognise the same content again.
    pub fn hash(&self) -> u64 {
        match self {
            LocalContent::Text(s) => fnv1a64(&[b"text", s.as_bytes()]),
            LocalContent::Image { png, .. } => fnv1a64(&[b"image", png]),
        }
    }

    /// A short, single-line description for logs and the developer panel. Never the full text.
    pub fn summary(&self) -> String {
        match self {
            LocalContent::Text(s) => {
                let one_line: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
                let preview: String = one_line.chars().take(48).collect();
                let more = if one_line.chars().count() > 48 { "…" } else { "" };
                format!("text, {} bytes: \"{preview}{more}\"", s.len())
            }
            LocalContent::Image { png, width, height } => format!("image, {width}×{height} px, {} bytes PNG", png.len()),
        }
    }
}

/// One state of the clipboard, as read after a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardChange {
    /// None when the content is private, written by AxiHub, of a kind not synced (files, other
    /// formats), or too large to read.
    pub content: Option<LocalContent>,
    /// The source marked it private (excluded from clipboard history or monitoring).
    pub sensitive: bool,
    /// AxiHub wrote it (received content being applied).
    pub own: bool,
    /// Why there is no content when that is not obvious from the flags (for example too large).
    pub skipped: Option<String>,
    /// The format names present, for diagnostics.
    pub formats: Vec<String>,
    /// The OS clipboard sequence number when it was read (Windows); 0 where there is none.
    pub sequence: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardError(pub String);

impl std::fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ClipboardError {}

impl From<super::Unsupported> for ClipboardError {
    fn from(e: super::Unsupported) -> Self {
        ClipboardError(e.to_string())
    }
}

/// Called on the watcher's own thread for each change made by another program.
pub type ChangeHandler = Box<dyn Fn(ClipboardChange) + Send + 'static>;

/// Watches the clipboard until stopped or dropped.
pub struct ClipboardWatcher {
    inner: Option<imp::Watcher>,
}

impl ClipboardWatcher {
    pub fn start(handler: ChangeHandler) -> Result<Self, ClipboardError> {
        Ok(Self { inner: Some(imp::Watcher::start(handler)?) })
    }

    pub fn stop(mut self) {
        if let Some(inner) = self.inner.take() {
            inner.stop();
        }
    }
}

impl Drop for ClipboardWatcher {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            inner.stop();
        }
    }
}

/// Reads the clipboard now. Private content is reported as such and not read.
pub fn read() -> Result<ClipboardChange, ClipboardError> {
    imp::read()
}

/// Puts content on the clipboard, marked as AxiHub's own so the watcher does not report it.
pub fn write(content: &LocalContent) -> Result<(), ClipboardError> {
    imp::write(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_content_without_dumping_it() {
        let text = LocalContent::Text("line one\n  line two ".repeat(10));
        let s = text.summary();
        assert!(s.starts_with("text, "));
        assert!(s.ends_with("…\""));
        assert!(!s.contains('\n'));
        assert_eq!(text.kind(), "text");
        assert_eq!(text.mime(), "text/plain");
        let img = LocalContent::Image { png: vec![1, 2, 3], width: 4, height: 5 };
        assert_eq!(img.summary(), "image, 4×5 px, 3 bytes PNG");
        assert_eq!(img.size(), 3);
        assert_ne!(img.hash(), LocalContent::Text(String::new()).hash());
    }
}
