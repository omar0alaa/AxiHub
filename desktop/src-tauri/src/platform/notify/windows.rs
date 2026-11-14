//! Toasts on Windows through `Windows.UI.Notifications`.
//!
//! - **Identity.** An unpackaged app needs an AppUserModelID that Windows knows, or its toasts are
//!   dropped. The installer's Start menu shortcut carries the bundle identifier as its AUMID; for
//!   a copy that was not installed (a development build), [`register_app_id`] writes the per-user
//!   registration `HKCU\Software\Classes\AppUserModelId\<id>` (display name and icon). This is the
//!   documented registration for unpackaged apps, the same thing the Windows App SDK does at
//!   first run; it is per user and changes no system setting.
//! - **Events.** Each toast's `Activated` event carries the pressed button's arguments and the
//!   typed reply; `Dismissed` with `UserCanceled` means the user closed it. Both fire on a thread
//!   pool thread while the app runs. The toast objects are kept until they are withdrawn, so the
//!   events still arrive when the toast is used from the notification centre.
//! - **Withdraw.** `ToastNotificationHistory::RemoveGroupedTagWithId` by tag and group.

use std::sync::Mutex;

use windows::{
    core::{Interface, HSTRING, IInspectable, PCWSTR},
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue, TypedEventHandler},
    Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ},
    UI::Notifications::{ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastNotification, ToastNotificationManager, ToastNotifier},
};

use super::{toast_xml, AppIdentity, NotificationSink, NotifyError, Presented, SinkEvent, SinkHandler};

/// All AxiHub toasts share one group, so the tag alone names a notification.
const GROUP: &str = "axihub";
/// How many shown toasts are kept for their events; the oldest are let go beyond this.
const KEEP: usize = 300;

fn err(context: &str, e: windows::core::Error) -> NotifyError {
    NotifyError(format!("{context}: {}", e.message()))
}

pub struct ToastSink {
    app_id: HSTRING,
    notifier: ToastNotifier,
    handler: SinkHandler,
    /// Shown toasts by tag, oldest first.
    live: Mutex<Vec<(String, ToastNotification)>>,
}

impl ToastSink {
    pub fn new(identity: AppIdentity, handler: SinkHandler) -> Result<Self, NotifyError> {
        register_app_id(&identity)?;
        let app_id = HSTRING::from(identity.app_id.as_str());
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id).map_err(|e| err("no toast notifier", e))?;
        Ok(Self { app_id, notifier, handler, live: Mutex::new(Vec::new()) })
    }

    fn build(&self, n: &Presented) -> Result<ToastNotification, NotifyError> {
        let doc = XmlDocument::new().map_err(|e| err("no XML document", e))?;
        doc.LoadXml(&HSTRING::from(toast_xml::toast_xml(n))).map_err(|e| err("the toast XML was rejected", e))?;
        let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| err("could not create the toast", e))?;
        toast.SetTag(&HSTRING::from(n.id.as_str())).map_err(|e| err("could not tag the toast", e))?;
        toast.SetGroup(&HSTRING::from(GROUP)).map_err(|e| err("could not group the toast", e))?;

        let id = n.id.clone();
        let handler = self.handler.clone();
        toast
            .Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, args| {
                let event = match args.as_ref().and_then(|a| a.cast::<ToastActivatedEventArgs>().ok()) {
                    Some(a) => {
                        let arguments = a.Arguments().map(|s| s.to_string()).unwrap_or_default();
                        let reply = a
                            .UserInput()
                            .ok()
                            .and_then(|input| input.Lookup(&HSTRING::from(toast_xml::REPLY_INPUT)).ok())
                            .and_then(|v| v.cast::<IPropertyValue>().ok())
                            .and_then(|v| v.GetString().ok())
                            .map(|s| s.to_string());
                        toast_xml::activation_event(&id, &arguments, reply)
                    }
                    None => SinkEvent::Opened { id: id.clone() },
                };
                handler(event);
                Ok(())
            }))
            .map_err(|e| err("could not listen to the toast", e))?;

        let id = n.id.clone();
        let handler = self.handler.clone();
        toast
            .Dismissed(&TypedEventHandler::<ToastNotification, ToastDismissedEventArgs>::new(move |_, args| {
                // Timed out means it moved to the notification centre; hidden means withdrawn by the app.
                if let Some(a) = args.as_ref() {
                    if a.Reason().ok() == Some(ToastDismissalReason::UserCanceled) {
                        handler(SinkEvent::Dismissed { id: id.clone() });
                    }
                }
                Ok(())
            }))
            .map_err(|e| err("could not listen to the toast", e))?;
        Ok(toast)
    }
}

impl NotificationSink for ToastSink {
    fn show(&self, n: &Presented) -> Result<(), NotifyError> {
        let toast = self.build(n)?;
        self.notifier.Show(&toast).map_err(|e| err("Windows did not show the toast", e))?;
        let mut live = self.live.lock().unwrap();
        live.retain(|(tag, _)| tag != &n.id);
        live.push((n.id.clone(), toast));
        if live.len() > KEEP {
            let excess = live.len() - KEEP;
            live.drain(..excess);
        }
        Ok(())
    }

    fn withdraw(&self, id: &str) -> Result<(), NotifyError> {
        self.live.lock().unwrap().retain(|(tag, _)| tag != id);
        let history = ToastNotificationManager::History().map_err(|e| err("no toast history", e))?;
        // Removing a toast that is already gone is not an error worth reporting.
        let _ = history.RemoveGroupedTagWithId(&HSTRING::from(id), &HSTRING::from(GROUP), &self.app_id);
        Ok(())
    }
}

// SAFETY: the WinRT objects held here are agile (usable from any thread), and the map is behind a mutex.
unsafe impl Send for ToastSink {}
unsafe impl Sync for ToastSink {}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Writes `HKCU\Software\Classes\AppUserModelId\<app id>` with the display name and icon, so
/// Windows shows this app's toasts under its own name. Idempotent.
pub fn register_app_id(identity: &AppIdentity) -> Result<(), NotifyError> {
    let path = wide(&format!("Software\\Classes\\AppUserModelId\\{}", identity.app_id));
    let mut key = HKEY::default();
    unsafe {
        let status = RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None);
        if status.is_err() {
            return Err(NotifyError(format!("could not register the app for notifications ({})", status.0)));
        }
        let mut values = vec![("DisplayName", identity.display_name.clone())];
        if let Some(icon) = &identity.icon_png {
            values.push(("IconUri", icon.to_string_lossy().into_owned()));
        }
        let mut result = Ok(());
        for (name, value) in values {
            let data = wide(&value);
            let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
            let status = RegSetValueExW(key, PCWSTR(wide(name).as_ptr()), None, REG_SZ, Some(bytes));
            if status.is_err() {
                result = Err(NotifyError(format!("could not register the app for notifications ({})", status.0)));
            }
        }
        let _ = RegCloseKey(key);
        result
    }
}
