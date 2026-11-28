//! Pop-out windows (design/tabletop/DESIGN.md 5.7): a device's live screen in its own window.
//!
//! One window per device, any number at once. Each is a second web view running the same live-screen
//! player as the main window (`popout.html`), without decorations (AxiHub draws its own title bar), and it
//! joins the device's running stream, so the stream is never decoded twice: the main window stops decoding
//! before the window opens. The first window opens at the right edge of the screen the main window is on;
//! each new one opens to the left of the last, vertically centred on it, so two screens land side by side.
//! The window-state plugin remembers each device's window (its label is per device), so a device's window
//! comes back where it was. Closing the main window to the tray leaves pop-outs open.
//!
//! Events to the main window: `popout_closed` `{ device_id, dock }` when a window goes away (`dock` is sent by
//! the window itself when its session moves back into the app; the shell always sends `dock: false` once the
//! window is destroyed).

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

pub const LABEL_PREFIX: &str = "popout-";

#[derive(Default)]
pub struct PopoutState {
    /// window label -> device id, in the order they were opened (last = newest)
    open: Mutex<Vec<(String, String)>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PopoutClosed {
    pub device_id: String,
    pub dock: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PopoutError {
    kind: &'static str,
    message: String,
}

type Reply<T> = Result<T, PopoutError>;

fn err(message: impl Into<String>) -> PopoutError {
    PopoutError { kind: "failed", message: message.into() }
}

/// A window label for a device: the prefix and the id's letters and digits (a device id is hex; a debug
/// build's `adb:<serial>` has other characters).
pub fn label_for(device_id: &str) -> String {
    let clean: String = device_id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(64).collect();
    format!("{LABEL_PREFIX}{clean}")
}

/// Percent-encodes a query value.
fn q(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for b in v.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The window's first size: the screen at 270 px wide for a phone and 600 px for a tablet, plus the title
/// bar (40) and the footer (52) and the 8 px margins.
pub fn first_size(kind: &str) -> (f64, f64) {
    if kind == "tablet" {
        (616.0, 40.0 + 600.0 / 1.49 + 52.0)
    } else {
        (286.0, 40.0 + 270.0 * 2400.0 / 1080.0 + 52.0)
    }
}

/// Where a new window goes, in logical pixels: right of the work area for the first, else to the left of
/// the newest one, vertically centred on it; kept inside the work area.
pub fn placement(work: (f64, f64, f64, f64), size: (f64, f64), last: Option<(f64, f64, f64, f64)>) -> (f64, f64) {
    let (wx, wy, ww, wh) = work;
    let (w, h) = size;
    let (mut x, mut y) = match last {
        Some((lx, ly, _lw, lh)) => (lx - w - 20.0, ly + (lh - h) / 2.0),
        None => (wx + ww - w - 28.0, wy + (wh - h) / 2.0),
    };
    x = x.max(wx + 8.0).min(wx + ww - w - 8.0);
    y = y.max(wy + 8.0).min(wy + (wh - h).max(8.0));
    (x, y)
}

// Async on purpose: building a window inside a synchronous command blocks the main thread that WebView2
// needs to create the window, and the new window stays blank (about:blank) for good.
#[tauri::command(rename_all = "snake_case")]
pub async fn popout_open<R: Runtime>(app: AppHandle<R>, device_id: String, name: String, kind: String, model: Option<String>) -> Reply<()> {
    let label = label_for(&device_id);
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    let state = app.state::<PopoutState>();
    let size = first_size(&kind);
    // The work area of the screen the main window is on (or the first screen).
    let main = app.get_webview_window(crate::window::MAIN);
    let monitor = main.as_ref().and_then(|w| w.current_monitor().ok().flatten()).or_else(|| app.primary_monitor().ok().flatten());
    let work = monitor
        .map(|m| {
            let s = m.scale_factor();
            let a = m.work_area();
            (a.position.x as f64 / s, a.position.y as f64 / s, a.size.width as f64 / s, a.size.height as f64 / s)
        })
        .unwrap_or((0.0, 0.0, 1920.0, 1040.0));
    let last = {
        let open = state.open.lock().unwrap();
        open.last().and_then(|(l, _)| app.get_webview_window(l)).and_then(|w| {
            let s = w.scale_factor().ok()?;
            let p = w.outer_position().ok()?;
            let z = w.outer_size().ok()?;
            Some((p.x as f64 / s, p.y as f64 / s, z.width as f64 / s, z.height as f64 / s))
        })
    };
    let (x, y) = placement(work, size, last);
    let mut url = format!("popout.html?device={}&name={}&kind={}", q(&device_id), q(&name), q(&kind));
    if let Some(m) = model.as_deref().filter(|m| !m.is_empty()) {
        url.push_str(&format!("&model={}", q(m)));
    }
    let min = if kind == "tablet" { (360.0, 300.0) } else { (200.0, 360.0) };
    let window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(url.into()))
        .title(format!("{name} · AxiHub"))
        .decorations(false)
        .resizable(true)
        .inner_size(size.0, size.1)
        .min_inner_size(min.0, min.1)
        .position(x, y)
        .focused(true)
        .visible(true)
        .build()
        .map_err(|e| err(format!("The window did not open: {e}")))?;
    // The window-state plugin may have moved it to where this device's window was last time. Make sure it
    // is on a screen at all.
    if let (Ok(p), Ok(s)) = (window.outer_position(), window.scale_factor()) {
        let (lx, ly) = (p.x as f64 / s, p.y as f64 / s);
        let on_screen = app.available_monitors().map(|ms| {
            ms.iter().any(|m| {
                let ms = m.scale_factor();
                let a = m.work_area();
                let (ax, ay, aw, ah) = (a.position.x as f64 / ms, a.position.y as f64 / ms, a.size.width as f64 / ms, a.size.height as f64 / ms);
                lx + 80.0 > ax && lx < ax + aw - 80.0 && ly >= ay - 10.0 && ly < ay + ah - 40.0
            })
        });
        if matches!(on_screen, Ok(false)) {
            let _ = window.set_position(LogicalPosition::new(x, y));
            let _ = window.set_size(LogicalSize::new(size.0, size.1));
        }
    }
    state.open.lock().unwrap().push((label, device_id));
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn popout_focus<R: Runtime>(app: AppHandle<R>, device_id: String) -> Reply<()> {
    let w = app.get_webview_window(&label_for(&device_id)).ok_or_else(|| err("That window is not open."))?;
    let _ = w.unminimize();
    let _ = w.show();
    w.set_focus().map_err(|e| err(e.to_string()))
}

/// Closes a device's window. The window stops its session when it closes.
#[tauri::command(rename_all = "snake_case")]
pub fn popout_close<R: Runtime>(app: AppHandle<R>, device_id: String) -> Reply<()> {
    if let Some(w) = app.get_webview_window(&label_for(&device_id)) {
        w.close().map_err(|e| err(e.to_string()))?;
    }
    Ok(())
}

/// The devices whose screen is in its own window now (for a main window that reloads).
#[tauri::command(rename_all = "snake_case")]
pub fn popout_list<R: Runtime>(app: AppHandle<R>) -> Vec<String> {
    let state = app.state::<PopoutState>();
    let open = state.open.lock().unwrap();
    open.iter().filter(|(l, _)| app.get_webview_window(l).is_some()).map(|(_, d)| d.clone()).collect()
}

/// A pop-out window was destroyed: forget it and tell the main window.
pub fn on_destroyed<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let state = app.state::<PopoutState>();
    let device = {
        let mut open = state.open.lock().unwrap();
        let at = open.iter().position(|(l, _)| l == label);
        at.map(|i| open.remove(i).1)
    };
    if let Some(device_id) = device {
        let _ = app.emit_to(crate::window::MAIN, "popout_closed", PopoutClosed { device_id, dock: false });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_safe_and_per_device() {
        assert_eq!(label_for("abc123"), "popout-abc123");
        assert_eq!(label_for("adb:192.0.2.5:5555"), "popout-adb_192_0_2_5_5555");
        assert_ne!(label_for("aa"), label_for("ab"));
    }

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(q("Pixel phone"), "Pixel%20phone");
        assert_eq!(q("a&b=c"), "a%26b%3Dc");
        assert_eq!(q("Größe"), "Gr%C3%B6%C3%9Fe");
    }

    #[test]
    fn first_window_at_the_right_edge_then_side_by_side() {
        let work = (0.0, 0.0, 1920.0, 1040.0);
        let phone = first_size("phone");
        let (x, y) = placement(work, phone, None);
        assert!((x - (1920.0 - phone.0 - 28.0)).abs() < 0.01);
        assert!((y - (1040.0 - phone.1) / 2.0).abs() < 0.01);
        let tablet = first_size("tablet");
        let (tx, ty) = placement(work, tablet, Some((x, y, phone.0, phone.1)));
        assert!((tx - (x - tablet.0 - 20.0)).abs() < 0.01, "to the left of the last one");
        assert!((ty + tablet.1 / 2.0 - (y + phone.1 / 2.0)).abs() < 0.01, "vertically centred on it");
    }

    #[test]
    fn placement_stays_on_the_screen() {
        let work = (0.0, 0.0, 800.0, 600.0);
        let (x, y) = placement(work, (616.0, 495.0), Some((10.0, 50.0, 286.0, 692.0)));
        assert!(x >= 8.0 && x + 616.0 <= 800.0);
        assert!(y >= 8.0);
    }
}
