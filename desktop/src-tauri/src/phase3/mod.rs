//! Phase 3 (docs/10-phase3-contract.md) in the desktop shell: messages, calls, media, storage, the
//! screen without debugging, and the small additions.
//!
//! - **Commands** ([`commands`]): every phase 3 contract command the UI calls, with the contract's
//!   name and arguments, mapped to the core method of the same name. The screen session commands
//!   live in `crate::screen::basic` (they feed the live-screen player).
//! - **Messages** ([`on_sms_changed`]): a text the core presents (`present`) becomes a system
//!   notification with a reply box while AxiHub's window is not in front; the window shows its own
//!   toast otherwise. A reply, Mark as read and Open come back here and go to the core.
//! - **Calls** ([`calls`]): the incoming-call window, the ringtone, and call control by the best
//!   route: the phone line over Bluetooth ([`callaudio`], `axihub-phoneline`) when it carries the
//!   phone, the core's `call_action` and `dial` otherwise.
//! - **Media** ([`media`]): this PC as a media source (Windows' system media sessions).
//! - **This computer** ([`system`]): its maker and model for the hello, the firewall rule shown to
//!   the user, and what closing the window does.

pub mod callaudio;
pub mod calls;
pub mod commands;
pub mod media;
pub mod system;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axihub_core::{Hub, SmsChanged, SmsMessage};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    phase2::report,
    platform::notify::{self, AppIdentity, NotificationSink, Presented, PresentedAction, SinkEvent},
};

/// Events the shell itself sends to the UI for phase 3.
pub mod events {
    /// Payload: `{ device_id, paper, thread }`. A message notification was opened (or "Open" pressed):
    /// show that device's Messages paper at the conversation.
    pub const SHELL_OPEN_PAPER: &str = "shell_open_paper";
    /// Payload: `{}`. The main window was closed for the first time and the user has not chosen what
    /// closing does: ask (Settings › This PC › When you close the window).
    pub const SHELL_CLOSE_ASKED: &str = "shell_close_asked";
}

/// What a message notification stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MessageTarget {
    source: String,
    thread: String,
    address: String,
    sim: Option<u32>,
}

/// Tauri managed state for phase 3.
#[derive(Default)]
pub struct Phase3 {
    sink: Mutex<Option<Arc<dyn NotificationSink>>>,
    /// Presentation id to the conversation it is about.
    messages: Arc<Mutex<HashMap<String, MessageTarget>>>,
}

/// Registers the state. Called once from `setup`, before the core starts.
pub fn init(app: &AppHandle) {
    app.manage(Phase3::default());
    calls::init(app);
    callaudio::init(app);
    media::init(app);
}

/// The core is up: start reporting what plays here, and let the views of the core's data folder
/// (thumbnails, quick-look copies, media pictures) be shown by the web view.
pub fn on_core_started(app: &AppHandle, hub: &Hub) {
    let base = hub.data_dir().to_path_buf();
    let scope = app.asset_protocol_scope();
    for dir in ["thumbs", "open", "art"] {
        if let Err(e) = scope.allow_directory(base.join(dir), true) {
            report(app, "files", format!("could not allow {dir} for the web view: {e}"));
        }
    }
    media::start(app);
}

// ---------------------------------------------------------------- messages

/// The platform half of `sms_changed`: a message the core presents becomes a system notification
/// with a reply box, unless AxiHub's window is in front (it shows its own toast then).
pub fn on_sms_changed(app: &AppHandle, hub: &Hub, ev: &SmsChanged) {
    if !ev.present || crate::window::is_in_front(app) {
        return;
    }
    let device_name = hub.list_paired().into_iter().find(|d| d.id == ev.item.source).map(|d| d.name).unwrap_or_else(|| "your phone".into());
    let presented = message_presentation(&ev.item, &device_name);
    let target = MessageTarget { source: ev.item.source.clone(), thread: ev.item.thread.clone(), address: ev.item.address.clone(), sim: ev.item.sim };
    let state = app.state::<Phase3>();
    match message_sink(app).and_then(|s| s.show(&presented).map_err(|e| e.to_string())) {
        Ok(()) => {
            state.messages.lock().unwrap().insert(presented.id.clone(), target);
            report(app, "messages", format!("showed a text from {} on {device_name}", presented.title));
        }
        Err(e) => report(app, "messages", format!("could not show a notification: {e}")),
    }
}

/// The reply box, Mark as read and Open, as the toast's actions (contract 10, "A text arriving").
pub const REPLY: &str = "reply";
pub const MARK_READ: &str = "mark_read";
pub const OPEN: &str = "open";

/// How a text is presented: the person, the text, "Pixel phone · Message", a reply box with Send,
/// Mark as read and Open. One notification per conversation, replaced by the newest text.
pub fn message_presentation(m: &SmsMessage, device_name: &str) -> Presented {
    let who = m.contact_name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| m.address.clone());
    Presented {
        id: notify::presentation_id(&m.source, &format!("sms:{}", m.thread)),
        title: who,
        text: m.body.chars().take(500).collect(),
        app_name: "Message".into(),
        device_name: device_name.to_string(),
        actions: vec![
            PresentedAction { id: REPLY.into(), label: "Type a reply".into(), input: true },
            PresentedAction { id: MARK_READ.into(), label: "Mark as read".into(), input: false },
            PresentedAction { id: OPEN.into(), label: "Open".into(), input: false },
        ],
        icon_path: None,
        dismiss: false,
    }
}

/// The notification sink for texts, created on first use. Its own sink (not phase 2's), so what the
/// user does with a text never reaches the notification machinery.
fn message_sink(app: &AppHandle) -> Result<Arc<dyn NotificationSink>, String> {
    let state = app.state::<Phase3>();
    let mut slot = state.sink.lock().unwrap();
    if let Some(s) = slot.as_ref() {
        return Ok(s.clone());
    }
    let identity = AppIdentity { app_id: app.config().identifier.clone(), display_name: app.package_info().name.clone(), icon_png: None };
    let handle = app.clone();
    let targets = state.messages.clone();
    let created = notify::system_sink(
        identity,
        Arc::new(move |event| {
            let id = match &event {
                SinkEvent::Opened { id } | SinkEvent::Action { id, .. } | SinkEvent::Dismissed { id } => id.clone(),
            };
            if matches!(event, SinkEvent::Dismissed { .. }) {
                targets.lock().unwrap().remove(&id);
                return;
            }
            let Some(t) = targets.lock().unwrap().get(&id).cloned() else { return };
            match event {
                SinkEvent::Opened { .. } | SinkEvent::Dismissed { .. } => open_conversation(&handle, Some(t)),
                SinkEvent::Action { action_id, text, .. } => {
                    match action_id.as_str() {
                        REPLY => {
                            let Some(body) = text else { return };
                            let handle = handle.clone();
                            tauri::async_runtime::spawn(async move {
                                let Some(hub) = crate::hub::current(&handle) else { return };
                                match hub.send_sms(&t.source, &t.address, &body, t.sim).await {
                                    Ok(_) => report(&handle, "messages", "reply handed to the phone"),
                                    Err(e) => report(&handle, "messages", format!("reply not sent: {e}")),
                                }
                            });
                        }
                        MARK_READ => {
                            let handle = handle.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Some(hub) = crate::hub::current(&handle) {
                                    if let Err(e) = hub.sms_mark_read(&t.source, &t.thread).await {
                                        report(&handle, "messages", format!("could not mark it read: {e}"));
                                    }
                                }
                            });
                        }
                        _ => open_conversation(&handle, Some(t)),
                    }
                }
            }
        }),
    )
    .map_err(|e| e.to_string())?;
    *slot = Some(created.clone());
    Ok(created)
}

fn open_conversation(app: &AppHandle, target: Option<MessageTarget>) {
    crate::window::show_main(app);
    if let Some(t) = target {
        let _ = app.emit(events::SHELL_OPEN_PAPER, serde_json::json!({ "device_id": t.source, "paper": "messages", "thread": t.thread }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axihub_core::{SmsDirection, SmsKind, SmsStatus};

    fn sms(contact: Option<&str>) -> SmsMessage {
        SmsMessage {
            source: "phone".into(),
            id: "m1".into(),
            seq: 1,
            thread: "t1".into(),
            address: "+15550142".into(),
            contact_name: contact.map(Into::into),
            direction: SmsDirection::Incoming,
            body: "Are you still bringing the salad?".into(),
            attachments: 0,
            kind: SmsKind::Sms,
            time: 1,
            read: false,
            status: SmsStatus::Received,
            sim: Some(1),
        }
    }

    #[test]
    fn a_text_is_presented_with_a_reply_box_and_no_dismiss_button() {
        let p = message_presentation(&sms(Some("Maya Okafor")), "Pixel phone");
        assert_eq!(p.title, "Maya Okafor");
        assert_eq!(p.app_name, "Message");
        assert!(!p.dismiss);
        let xml = notify::toast_xml::toast_xml(&p);
        assert!(xml.contains("placeHolderContent=\"Type a reply…\""));
        assert!(xml.contains("content=\"Mark as read\""));
        assert!(xml.contains("content=\"Open\""));
        assert!(!xml.contains("content=\"Dismiss\""));
        assert!(xml.contains("Message · Pixel phone"));
    }

    #[test]
    fn one_notification_per_conversation_and_the_number_without_a_name() {
        let a = message_presentation(&sms(None), "Pixel phone");
        let mut other = sms(None);
        other.id = "m2".into();
        assert_eq!(a.id, message_presentation(&other, "Pixel phone").id);
        assert_eq!(a.title, "+15550142");
    }
}
