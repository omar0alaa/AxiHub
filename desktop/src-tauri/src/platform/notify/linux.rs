//! System notifications on Linux: not built yet. Same interface as `windows.rs`.
//!
//! The plan: `org.freedesktop.Notifications` over D-Bus (`zbus`). `Notify` with the title, the
//! text and the app and device in the body; actions as `[id, label]` pairs plus a `dismiss`
//! action; replace by passing the previous notification id; withdraw with `CloseNotification`.
//! `ActionInvoked` gives the pressed action, `NotificationClosed` with reason 2 a dismissal by
//! the user. Inline reply: KDE Plasma supports the `inline-reply` action and the
//! `NotificationReplied` signal (advertised as the `inline-reply` server capability); elsewhere a
//! reply action opens the app on that device's notifications.

use super::{AppIdentity, NotificationSink, NotifyError, Presented, SinkHandler};
use crate::platform::Unsupported;

pub struct DbusSink;

impl DbusSink {
    pub fn new(_identity: AppIdentity, _handler: SinkHandler) -> Result<Self, NotifyError> {
        Err(Unsupported("System notifications").into())
    }
}

impl NotificationSink for DbusSink {
    fn show(&self, _n: &Presented) -> Result<(), NotifyError> {
        Err(Unsupported("System notifications").into())
    }

    fn withdraw(&self, _id: &str) -> Result<(), NotifyError> {
        Ok(())
    }
}
