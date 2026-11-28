//! System notifications for notifications synced from other devices (the "sink" side of
//! docs/09-phase2-contract.md).
//!
//! A [`Presented`] notification shows the title, the text, and the app and device it came from,
//! with a reply box when the original offered a reply, its other actions as buttons, and a
//! Dismiss button. What the user does with it comes back through the [`SinkHandler`] as a
//! [`SinkEvent`]; the caller (the phase 2 seam) turns that into `notification_action` or
//! `notification_dismiss` for the core. [`NotificationSink::withdraw`] removes it when it was
//! dismissed on another device.
//!
//! **Why not tauri-plugin-notification.** On desktop the plugin shows a title, a body and an
//! icon, nothing more: action buttons and inline reply are implemented for mobile only, there is
//! no activation callback that carries a button or typed text, and a shown notification cannot be
//! withdrawn by tag. All three are needed here, so Windows uses the WinRT toast API
//! (`Windows.UI.Notifications`) directly: toast XML with `<input>` and `<action>`, the
//! `Activated` and `Dismissed` events on each toast, and `ToastNotificationHistory` to withdraw.
//! On Linux the same interface will sit on `org.freedesktop.Notifications` (actions, and inline
//! reply where the desktop offers it; KDE Plasma does).

pub mod toast_xml;

#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
mod linux;

use std::{path::PathBuf, sync::Arc};

use super::fnv1a64;

/// An action the original notification offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentedAction {
    pub id: String,
    pub label: String,
    /// Takes typed text (a reply).
    pub input: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presented {
    /// Stable for the life of the notification; see [`presentation_id`].
    pub id: String,
    pub title: String,
    pub text: String,
    pub app_name: String,
    /// The device it came from, e.g. "Pixel phone".
    pub device_name: String,
    pub actions: Vec<PresentedAction>,
    /// A PNG of the app's icon, when the core has it.
    pub icon_path: Option<PathBuf>,
    /// Offer a Dismiss button (synced notifications); a text from the phone has none.
    pub dismiss: bool,
}

/// What the user did with a presented notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinkEvent {
    /// Clicked the body: open the app on that device's notifications.
    Opened { id: String },
    /// Pressed an action button; `text` is the typed reply for an input action.
    Action { id: String, action_id: String, text: Option<String> },
    /// Pressed Dismiss, or swiped the notification away.
    Dismissed { id: String },
}

pub type SinkHandler = Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyError(pub String);

impl std::fmt::Display for NotifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotifyError {}

impl From<super::Unsupported> for NotifyError {
    fn from(e: super::Unsupported) -> Self {
        NotifyError(e.to_string())
    }
}

pub trait NotificationSink: Send + Sync {
    /// Shows it, or replaces the one with the same id.
    fn show(&self, n: &Presented) -> Result<(), NotifyError>;
    /// Removes it from the screen and the notification centre. Not an error when it is gone.
    fn withdraw(&self, id: &str) -> Result<(), NotifyError>;
}

/// How AxiHub identifies itself to the notification system.
#[derive(Debug, Clone)]
pub struct AppIdentity {
    /// The bundle identifier, which the installer also uses as the shortcut's AppUserModelID.
    pub app_id: String,
    pub display_name: String,
    /// A PNG for the notification header.
    pub icon_png: Option<PathBuf>,
}

/// The system's notification service.
pub fn system_sink(identity: AppIdentity, handler: SinkHandler) -> Result<Arc<dyn NotificationSink>, NotifyError> {
    #[cfg(windows)]
    {
        Ok(Arc::new(windows::ToastSink::new(identity, handler)?))
    }
    #[cfg(not(windows))]
    {
        Ok(Arc::new(linux::DbusSink::new(identity, handler)?))
    }
}

/// The id of a synced notification's presentation: 16 hex characters from its source and key,
/// short enough for a Windows toast tag (at most 64) and stable across restarts.
pub fn presentation_id(source: &str, key: &str) -> String {
    format!("{:016x}", fnv1a64(&[source.as_bytes(), key.as_bytes()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_ids_are_short_stable_and_distinct() {
        let a = presentation_id("phone", "0|com.whatsapp|1|null|10123");
        assert_eq!(a.len(), 16);
        assert_eq!(a, presentation_id("phone", "0|com.whatsapp|1|null|10123"));
        assert_ne!(a, presentation_id("tablet", "0|com.whatsapp|1|null|10123"));
    }
}
