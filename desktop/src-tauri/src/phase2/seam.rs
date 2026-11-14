//! **THE SEAM.** Every call the desktop shell's platform pieces make into the core for phase 2
//! goes through [`CoreSeam`]. The platform pieces run on OS callback threads (the clipboard
//! listener, toast activation), so the methods are synchronous; [`HubSeam`], the one
//! implementation, spawns the async core calls on Tauri's runtime and logs a failure.
//!
//! The seam holds the app handle, not the `Hub`: the core starts after the platform state is
//! registered (and can be started again after a failed start), so each call looks the running hub
//! up when it is made and fails with the core's own error (`stopped`, or why the start failed) when
//! there is none.

use axihub_core::{ClipboardContent, CoreError, Hub};
use tauri::{AppHandle, Manager};

use crate::hub::HubState;

pub trait CoreSeam: Send + Sync + 'static {
    /// Contract: `clipboard_local_changed(content, sensitive)`. Called for every change another
    /// program made to the local clipboard. `content` is `None` only when `sensitive`: content its
    /// source marked private is not read by the shell (see `crate::platform::clipboard`).
    fn clipboard_local_changed(&self, content: Option<ClipboardContent>, sensitive: bool) -> Result<(), CoreError>;

    /// Contract: `notification_action(source, key, action_id, text)`. A button or a reply on a
    /// presented notification.
    fn notification_action(&self, source: &str, key: &str, action_id: &str, text: Option<String>) -> Result<(), CoreError>;

    /// Contract: `notification_dismiss(source, key)`. The user dismissed a presented notification.
    fn notification_dismiss(&self, source: &str, key: &str) -> Result<(), CoreError>;

    /// This device's ID (the `origin` of local clipboard content). Contract: `get_self().id`.
    fn self_id(&self) -> Option<String>;

    /// A paired device's name, for "via Pixel phone". Contract: `list_paired()`.
    fn device_name(&self, id: &str) -> Option<String>;
}

/// The seam over the running core.
pub struct HubSeam {
    app: AppHandle,
}

impl HubSeam {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }

    fn hub(&self) -> Result<Hub, CoreError> {
        match self.app.try_state::<HubState>() {
            Some(state) => crate::hub::running(&state),
            None => Err(CoreError::Stopped),
        }
    }
}

impl CoreSeam for HubSeam {
    fn clipboard_local_changed(&self, content: Option<ClipboardContent>, sensitive: bool) -> Result<(), CoreError> {
        self.hub()?.clipboard_local_changed(content, sensitive)
    }

    fn notification_action(&self, source: &str, key: &str, action_id: &str, text: Option<String>) -> Result<(), CoreError> {
        let hub = self.hub()?;
        let (source, key, action_id) = (source.to_string(), key.to_string(), action_id.to_string());
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = hub.notification_action(&source, &key, &action_id, text).await {
                super::report(&app, "notifications", format!("core: {e}"));
            }
        });
        Ok(())
    }

    fn notification_dismiss(&self, source: &str, key: &str) -> Result<(), CoreError> {
        let hub = self.hub()?;
        let (source, key) = (source.to_string(), key.to_string());
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = hub.notification_dismiss(&source, &key).await {
                super::report(&app, "notifications", format!("core: {e}"));
            }
        });
        Ok(())
    }

    fn self_id(&self) -> Option<String> {
        self.hub().ok().map(|h| h.get_self().id)
    }

    fn device_name(&self, id: &str) -> Option<String> {
        self.hub().ok()?.list_paired().into_iter().find(|d| d.id == id).map(|d| d.name)
    }
}
