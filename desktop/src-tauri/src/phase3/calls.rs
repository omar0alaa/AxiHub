//! Calls on this PC (design spec 3.1 to 3.3): the incoming-call window, its sound, and call control
//! by the best route.
//!
//! - **The call window** is a small borderless window (`callwin.html`), always on top, kept out of
//!   the taskbar, at the bottom right of the screen the pointer is on, 16 px above the taskbar. It is
//!   shown without taking the keyboard (Windows: `WS_EX_NOACTIVATE` and `SW_SHOWNOACTIVATE`), so
//!   someone typing in another app keeps typing. It appears when a call rings (`calls_changed` with
//!   `ring`) and while a call is in progress, and steps aside while the main window shows that phone's
//!   Calls paper ([`set_suppressed`]); a ringing call always shows. It hides itself after the call
//!   ended and it said so.
//! - **The sound** of a ringing call is the system's looping call sound (silent while Windows says
//!   not to disturb), until the call is answered, declined, silenced or gone.
//! - **Control** ([`control`], [`dial`]): through the phone line when it carries that phone
//!   (`callaudio::connected_line`), so the sound comes to this PC; through the core's `call_action`
//!   and `dial` otherwise, where the sound stays on the phone. Silence is always the core's.
//!   With the phone-line fake (development), the phone's side is acted out too: a ringing hub call
//!   rings on the fake line, and actions taken on the line are also sent to the phone through the
//!   core, as a real phone would see them over Bluetooth.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

use axihub_core::{CallAction, CallInfo, CallState, CallsChanged, CoreError};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

use super::callaudio;
use crate::{phase2::report, platform::ring::CallSound};

pub const LABEL: &str = "call";
const WIDTH: f64 = 400.0;
const INSET: f64 = 16.0;

#[derive(Default)]
pub struct CallsShell {
    /// Calls in progress per source, as last reported.
    calls: Mutex<HashMap<String, Vec<CallInfo>>>,
    /// Calls silenced here (the sound stops; the window says "Silenced").
    silenced: Mutex<HashSet<String>>,
    /// Hub calls already rung on the phone-line fake.
    faked: Mutex<HashSet<String>>,
    /// The main window shows a phone's Calls paper: its banner carries the call.
    suppressed: Mutex<Option<String>>,
    shown: AtomicBool,
    sound: CallSound,
}

pub fn init(app: &AppHandle) {
    app.manage(CallsShell::default());
}

/// The platform half of `calls_changed`.
pub fn on_calls_changed(app: &AppHandle, ev: &CallsChanged) {
    let state = app.state::<CallsShell>();
    state.calls.lock().unwrap().insert(ev.source.clone(), ev.calls.clone());
    let ringing: Vec<&CallInfo> = ev.calls.iter().filter(|c| c.state == CallState::Ringing).collect();
    {
        let mut silenced = state.silenced.lock().unwrap();
        let live: HashSet<String> = all_calls(app).into_iter().map(|c| key(&c.source, &c.id)).collect();
        silenced.retain(|k| live.contains(k));
    }
    let any_ringing = all_calls(app).iter().any(|c| c.state == CallState::Ringing && !state.silenced.lock().unwrap().contains(&key(&c.source, &c.id)));
    if any_ringing {
        state.sound.start();
    } else {
        state.sound.stop();
    }
    if ev.ring || (!ev.calls.is_empty() && !is_suppressed(app, &ev.source)) {
        show(app);
    } else if !ev.calls.is_empty() && !any_ringing && is_suppressed(app, &ev.source) {
        // Answered while the main window shows this phone's Calls paper: its banner carries the call.
        hide(app);
    }
    if let Some(fake) = callaudio::fake(app) {
        if let Some((_, line)) = callaudio::connected_line(app, &ev.source) {
            let mut faked = state.faked.lock().unwrap();
            for c in &ringing {
                if faked.insert(key(&ev.source, &c.id)) {
                    let _ = fake.ring(&line, c.number.as_deref(), c.contact_name.as_deref());
                }
            }
            let live: HashSet<String> = ev.calls.iter().map(|c| key(&ev.source, &c.id)).collect();
            let gone: Vec<String> = faked.iter().filter(|k| k.starts_with(&format!("{}|", ev.source)) && !live.contains(*k)).cloned().collect();
            for k in gone {
                faked.remove(&k);
                // The phone ended it: the line's call ends as well.
                let _ = fake.remote_hang_up(&line);
            }
        }
    }
}

fn key(source: &str, id: &str) -> String {
    format!("{source}|{id}")
}

fn all_calls(app: &AppHandle) -> Vec<CallInfo> {
    app.state::<CallsShell>().calls.lock().unwrap().values().flatten().cloned().collect()
}

fn is_suppressed(app: &AppHandle, source: &str) -> bool {
    app.state::<CallsShell>().suppressed.lock().unwrap().as_deref() == Some(source)
}

// ---------------------------------------------------------------- the window

/// Where the window goes: the bottom right of the work area of the monitor the pointer is on.
fn place(app: &AppHandle, height: f64) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    let cursor = app.cursor_position().ok();
    let monitors = app.available_monitors().ok()?;
    let m = cursor
        .and_then(|c| {
            monitors.iter().find(|m| {
                let p = m.position();
                let s = m.size();
                c.x >= p.x as f64 && c.y >= p.y as f64 && c.x < (p.x + s.width as i32) as f64 && c.y < (p.y + s.height as i32) as f64
            })
        })
        .or_else(|| monitors.first())?;
    let scale = m.scale_factor();
    let area = m.work_area();
    let w = (WIDTH * scale).round() as u32;
    let h = (height * scale).round() as u32;
    let x = area.position.x + area.size.width as i32 - w as i32 - (INSET * scale) as i32;
    let y = area.position.y + area.size.height as i32 - h as i32 - (INSET * scale) as i32;
    Some((PhysicalPosition::new(x, y), PhysicalSize::new(w, h)))
}

fn ensure_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some(w);
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("callwin.html".into()))
        .title("AxiHub call")
        .decorations(false)
        .always_on_top(true)
        .focused(false)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .shadow(true)
        .inner_size(WIDTH, 150.0)
        .build();
    match built {
        Ok(w) => {
            #[cfg(windows)]
            no_activate(&w);
            Some(w)
        }
        Err(e) => {
            report(app, "calls", format!("could not open the call window: {e}"));
            None
        }
    }
}

/// The window never takes the keyboard: clicks reach its buttons, keys stay where they were.
#[cfg(windows)]
fn no_activate(w: &tauri::WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
    if let Ok(hwnd) = w.hwnd() {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
        }
    }
}

/// Shows the window at its place without activating it.
pub fn show(app: &AppHandle) {
    let state = app.state::<CallsShell>();
    let Some(w) = ensure_window(app) else { return };
    if state.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    let height = w.inner_size().ok().zip(w.scale_factor().ok()).map(|(s, f)| s.height as f64 / f).unwrap_or(150.0);
    if let Some((pos, size)) = place(app, height) {
        let _ = w.set_size(size);
        let _ = w.set_position(pos);
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        if let Ok(hwnd) = w.hwnd() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let _ = w.set_always_on_top(true);
    }
    #[cfg(not(windows))]
    {
        let _ = w.show();
    }
    let _ = app.emit_to(LABEL, "callwin_shown", ());
}

pub fn hide(app: &AppHandle) {
    let state = app.state::<CallsShell>();
    state.shown.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(LABEL) {
        // Shown with the system's own call (SW_SHOWNOACTIVATE), so hidden the same way: the window
        // library does not know it was shown and would skip its own hide.
        #[cfg(windows)]
        {
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            if let Ok(hwnd) = w.hwnd() {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = w.hide();
        }
    }
}

/// The window's content changed height (ringing to in a call): keep its bottom edge where it was.
pub fn resize(app: &AppHandle, height: f64) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    if let Some((pos, size)) = place(app, height.clamp(100.0, 400.0)) {
        let _ = w.set_size(size);
        let _ = w.set_position(pos);
    }
}

/// The main window shows (or stopped showing) a phone's Calls paper.
pub fn set_suppressed(app: &AppHandle, source: Option<String>) {
    let state = app.state::<CallsShell>();
    *state.suppressed.lock().unwrap() = source.clone();
    let calls = all_calls(app);
    let ringing = calls.iter().any(|c| c.state == CallState::Ringing);
    match source {
        Some(s) if !ringing && calls.iter().all(|c| c.source == s) => hide(app),
        _ if !calls.is_empty() => show(app),
        _ => {}
    }
}

// ---------------------------------------------------------------- control

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hear {
    Pc,
    Phone,
}

/// Answer, decline, silence, mute, unmute or hang up a call of `source`, by the best route.
pub async fn control(app: &AppHandle, source: &str, call_id: &str, action: CallAction) -> Result<(), CoreError> {
    let hub = crate::hub::current(app).ok_or(CoreError::Stopped)?;
    let state = app.state::<CallsShell>();
    if action == CallAction::Silence || action == CallAction::Answer || action == CallAction::Decline {
        state.silenced.lock().unwrap().insert(key(source, call_id));
        if !all_calls(app).iter().any(|c| c.state == CallState::Ringing && !state.silenced.lock().unwrap().contains(&key(&c.source, &c.id))) {
            state.sound.stop();
        }
    }
    let number = all_calls(app).into_iter().find(|c| c.source == source && c.id == call_id).and_then(|c| c.number);
    let line = if action == CallAction::Silence { None } else { callaudio::connected_line(app, source) };
    let Some((backend, phone)) = line else {
        return hub.call_action(source, call_id, action).await;
    };
    let line_call = callaudio::matching_call(&callaudio::line_calls(app, &phone), number.as_deref());
    let b = backend.clone();
    let p = phone.clone();
    let r = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let c = line_call.as_deref();
        match action {
            CallAction::Answer => b.answer(&p, c, Some(callaudio::to_target(true))).map(|_| ()),
            CallAction::Decline => b.reject(&p, c),
            CallAction::HangUp => b.hang_up(&p, c),
            CallAction::Mute => b.set_muted(&p, c, true).map(|_| ()),
            CallAction::Unmute => b.set_muted(&p, c, false).map(|_| ()),
            CallAction::Silence => Ok(()),
        }
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| CoreError::Failed(e.to_string()))?;
    if let Err(e) = r {
        report(app, "calls", format!("the phone line refused {action:?}: {e}; asking the phone instead"));
        return hub.call_action(source, call_id, action).await;
    }
    // The fake has no phone behind it: tell the phone what it would have seen over Bluetooth.
    if callaudio::fake(app).is_some() {
        hub.call_action(source, call_id, action).await?;
    }
    Ok(())
}

/// Places a call on the phone; through the phone line (sound on this PC) when it carries the phone.
pub async fn dial(app: &AppHandle, source: &str, number: &str, sim: Option<u32>) -> Result<(), CoreError> {
    let hub = crate::hub::current(app).ok_or(CoreError::Stopped)?;
    let Some((backend, phone)) = callaudio::connected_line(app, source) else {
        return hub.dial(source, number, sim).await;
    };
    let n = number.to_string();
    let r = tauri::async_runtime::spawn_blocking(move || backend.dial(&phone, &n, Some(callaudio::to_target(true))).map(|_| ()).map_err(|e| e.to_string()))
        .await
        .map_err(|e| CoreError::Failed(e.to_string()))?;
    if r.is_err() || callaudio::fake(app).is_some() {
        // The line could not place it (or is the fake): the phone places it, the sound stays there.
        return hub.dial(source, number, sim).await;
    }
    Ok(())
}

/// Moves a call's sound between this PC and the phone (the phone line only).
pub async fn route(app: &AppHandle, source: &str, call_id: &str, to: Hear) -> Result<(), String> {
    let (backend, phone) = callaudio::connected_line(app, source).ok_or("The phone line is not connected, so the sound stays on the phone.")?;
    let number = all_calls(app).into_iter().find(|c| c.source == source && c.id == call_id).and_then(|c| c.number);
    let line_call = callaudio::matching_call(&callaudio::line_calls(app, &phone), number.as_deref());
    tauri::async_runtime::spawn_blocking(move || backend.route_audio(&phone, line_call.as_deref(), callaudio::to_target(to == Hear::Pc)).map(|_| ()).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- commands

#[tauri::command(rename_all = "snake_case")]
pub async fn call_control(app: AppHandle, source: String, call_id: String, action: CallAction) -> Result<(), CoreError> {
    control(&app, &source, &call_id, action).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn call_dial(app: AppHandle, source: String, number: String, sim: Option<u32>) -> Result<(), CoreError> {
    dial(&app, &source, &number, sim).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn call_route(app: AppHandle, source: String, call_id: String, to: Hear) -> Result<(), String> {
    route(&app, &source, &call_id, to).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn callwin_hide(app: AppHandle) {
    hide(&app);
}

#[tauri::command(rename_all = "snake_case")]
pub fn callwin_resize(app: AppHandle, height: f64) {
    resize(&app, height);
}

#[tauri::command(rename_all = "snake_case")]
pub fn callwin_set_suppressed(app: AppHandle, source: Option<String>) {
    set_suppressed(&app, source);
}

/// The call window's "Open in AxiHub": the main window, at that phone's Calls paper.
#[tauri::command(rename_all = "snake_case")]
pub fn callwin_open_main(app: AppHandle, device_id: String) {
    crate::window::show_main(&app);
    let _ = app.emit_to(crate::window::MAIN, super::events::SHELL_OPEN_PAPER, serde_json::json!({ "device_id": device_id, "paper": "calls", "thread": null }));
}

/// Which calls were silenced here (the call window says "Silenced" for them).
#[tauri::command(rename_all = "snake_case")]
pub fn calls_silenced(app: AppHandle) -> Vec<String> {
    app.state::<CallsShell>().silenced.lock().unwrap().iter().cloned().collect()
}

// ---- call sound (axihub-phoneline)

#[tauri::command(rename_all = "snake_case")]
pub fn call_audio_state(app: AppHandle) -> callaudio::CallAudioView {
    callaudio::view(&app)
}

/// Starts the phone-line backend (the setup card is on screen). Harmless when it runs.
#[tauri::command(rename_all = "snake_case")]
pub fn call_audio_start(app: AppHandle) {
    callaudio::start(&app);
}

/// "Ask Windows": the one step that registers AxiHub for the phone line. Only from the user's click.
#[tauri::command(rename_all = "snake_case")]
pub async fn call_audio_setup(app: AppHandle, device_id: String, phone_id: Option<String>) -> Result<axihub_phoneline::PhoneStatus, String> {
    let name = crate::hub::current(&app).and_then(|h| h.list_paired().into_iter().find(|d| d.id == device_id)).map(|d| d.name).unwrap_or_default();
    let phone_id = match phone_id {
        Some(p) => p,
        None => callaudio::guess_line(&callaudio::view(&app).phones, &name).ok_or("Choose which phone line is this phone.")?,
    };
    tauri::async_runtime::spawn_blocking(move || callaudio::setup(&app, &device_id, &phone_id)).await.map_err(|e| e.to_string())?
}

#[tauri::command(rename_all = "snake_case")]
pub fn call_audio_decline(app: AppHandle, device_id: String) -> Result<(), String> {
    callaudio::decline(&app, &device_id)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn call_audio_forget(app: AppHandle, device_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || callaudio::forget(&app, &device_id)).await.map_err(|e| e.to_string())?
}
