//! The developer panel's commands (the UI's hidden "Platform checks" page, Ctrl+Shift+D).
//!
//! Each drives a phase 2 platform piece through the same function the core's events will use
//! once the core supports phase 2, with test data in place of a real device. Results come back
//! as `dev_platform_event`s (see `phase2::report`). Release builds refuse every one of them.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{
    phase2::{self, Phase2},
    platform::clipboard::{self, dib},
};
use axihub_core::{ClipboardContent, ClipboardKind, ClipboardReceived, DeviceRef, NotificationAction, NotificationChanged, NotificationItem, NotificationState};

/// The device the test data pretends to come from.
const TEST_DEVICE: &str = "dev-test-device";
const TEST_DEVICE_NAME: &str = "Test phone (developer panel)";

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

fn debug_only() -> Result<(), String> {
    if cfg!(debug_assertions) {
        Ok(())
    } else {
        Err("The developer panel is only available in debug builds.".into())
    }
}

/// Starts or stops the clipboard listener (the same one that feeds the core).
#[tauri::command(rename_all = "snake_case")]
pub fn dev_clipboard_watch(app: AppHandle, on: bool) -> Result<bool, String> {
    debug_only()?;
    if on {
        phase2::start_clipboard_sync(&app)?;
    } else {
        phase2::stop_clipboard_sync(&app);
    }
    Ok(phase2::clipboard_sync_running(&app))
}

#[derive(Serialize)]
pub struct ClipboardSnapshot {
    pub summary: Option<String>,
    pub sensitive: bool,
    pub own: bool,
    pub skipped: Option<String>,
    pub formats: Vec<String>,
    pub sequence: u32,
    pub watching: bool,
}

/// Reads the clipboard now, as the listener would.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_clipboard_read(app: AppHandle) -> Result<ClipboardSnapshot, String> {
    debug_only()?;
    let c = clipboard::read().map_err(|e| e.to_string())?;
    Ok(ClipboardSnapshot {
        summary: c.content.as_ref().map(|c| c.summary()),
        sensitive: c.sensitive,
        own: c.own,
        skipped: c.skipped,
        formats: c.formats,
        sequence: c.sequence,
        watching: phase2::clipboard_sync_running(&app),
    })
}

/// Applies text as if it had arrived from another device (`clipboard_received` with `apply`).
#[tauri::command(rename_all = "snake_case")]
pub fn dev_clipboard_apply_text(app: AppHandle, text: String) -> Result<(), String> {
    debug_only()?;
    let ev = ClipboardReceived {
        from: TEST_DEVICE.into(),
        content: ClipboardContent {
            kind: ClipboardKind::Text,
            mime: "text/plain".into(),
            size: text.len() as u64,
            text: Some(text),
            data_path: None,
            origin: TEST_DEVICE.into(),
            time: phase2::now_ms() as u64,
        },
        apply: true,
    };
    phase2::on_clipboard_received(&app, &ev)
}

/// Applies a generated 96×64 image as if it had arrived from another device.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_clipboard_apply_image(app: AppHandle) -> Result<(), String> {
    debug_only()?;
    let png = dib::encode_png(&dib::test_pattern(96, 64))?;
    let local = clipboard::LocalContent::Image { png, width: 96, height: 64 };
    let content = phase2::to_contract_content(&app, &local, TEST_DEVICE.into())?;
    phase2::on_clipboard_received(&app, &ClipboardReceived { from: TEST_DEVICE.into(), content, apply: true })
}

/// Shows a test notification through the real presentation path. Returns its key.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_notify_show(app: AppHandle, title: String, text: String, with_reply: bool) -> Result<String, String> {
    debug_only()?;
    let key = format!("dev-{}", NEXT_KEY.fetch_add(1, Ordering::SeqCst));
    let mut actions = Vec::new();
    if with_reply {
        actions.push(NotificationAction { id: "reply".into(), label: "Reply".into(), input: true });
    }
    actions.push(NotificationAction { id: "mark_read".into(), label: "Mark as read".into(), input: false });
    let ev = NotificationChanged { item: test_item(&key, title, text, actions, NotificationState::Active), is_new: true, backfill: false, stored: true, present: true };
    phase2::present(&app, &ev, TEST_DEVICE_NAME, None)?;
    Ok(key)
}

/// Withdraws a test notification, as when it is dismissed on its device.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_notify_withdraw(app: AppHandle, key: String) -> Result<(), String> {
    debug_only()?;
    let ev = NotificationChanged { item: test_item(&key, String::new(), String::new(), vec![], NotificationState::Dismissed), is_new: false, backfill: false, stored: true, present: false };
    phase2::present(&app, &ev, TEST_DEVICE_NAME, None)
}

fn test_item(key: &str, title: String, text: String, actions: Vec<NotificationAction>, state: NotificationState) -> NotificationItem {
    let now = phase2::now_ms();
    NotificationItem {
        source: TEST_DEVICE.into(),
        key: key.into(),
        seq: now as u64,
        app_id: "dev.axihub.test".into(),
        app_name: "Messages".into(),
        title,
        text,
        time: now as u64,
        icon: None,
        actions,
        state,
        dismissed_at: if state == NotificationState::Dismissed { Some(now as u64) } else { None },
    }
}

/// Starts or stops the ring sound through the `ring_requested` / `ring_stopped` handlers.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_ring(app: AppHandle, on: bool) -> Result<bool, String> {
    debug_only()?;
    let from = DeviceRef { from: TEST_DEVICE.into() };
    if on {
        phase2::on_ring_requested(&app, &from)?;
    } else {
        phase2::on_ring_stopped(&app, Some(&from));
    }
    Ok(app.state::<Phase2>().ring.is_playing())
}

/// The paths of the last files dropped on the window.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_last_drop(app: AppHandle) -> Result<Vec<String>, String> {
    debug_only()?;
    Ok(app.state::<Phase2>().last_drop.lock().unwrap().clone())
}
