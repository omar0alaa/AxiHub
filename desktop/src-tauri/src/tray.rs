//! The tray icon and its menu.
//!
//! Menu layout:
//!   Open AxiHub
//!   ─────────────
//!   (device status section)   ← one line per paired device; `set_device_lines`, from `paired_changed`
//!   ─────────────
//!   Quit AxiHub
//!
//! On KDE Plasma the icon is a StatusNotifierItem through libappindicator, which
//! shows the menu on any click; left-click-to-open applies on Windows.

use tauri::menu::{Menu, MenuBuilder, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Runtime};

use crate::window;

pub const TRAY_ID: &str = "main";
const OPEN: &str = "open";
const QUIT: &str = "quit";
const DEVICE_PREFIX: &str = "device:";

pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let menu = build_menu(app, &[])?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("default window icon".into()))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("AxiHub")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                OPEN => window::show_main(app),
                QUIT => window::quit(app),
                other if other.starts_with(DEVICE_PREFIX) => window::show_main(app),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::toggle_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// One line per paired device in the tray menu, e.g. ("OnePlus Ace 3", "Online · 64%").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceLine {
    pub id: String,
    pub name: String,
    pub detail: String,
}

fn build_menu<R: Runtime>(app: &AppHandle<R>, devices: &[DeviceLine]) -> tauri::Result<Menu<R>> {
    let open = MenuItem::with_id(app, OPEN, "Open AxiHub", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit AxiHub", true, None::<&str>)?;
    let mut builder = MenuBuilder::new(app).item(&open).item(&PredefinedMenuItem::separator(app)?);

    if devices.is_empty() {
        // Shown until a device is paired.
        let none = MenuItem::with_id(app, "device-status", "No paired devices yet", false, None::<&str>)?;
        builder = builder.item(&none);
    } else {
        for d in devices {
            let item = MenuItem::with_id(app, format!("{DEVICE_PREFIX}{}", d.id), format!("{}  ·  {}", d.name, d.detail), true, None::<&str>)?;
            builder = builder.item(&item);
        }
    }

    builder.item(&PredefinedMenuItem::separator(app)?).item(&quit).build()
}

/// Replaces the device section of the tray menu. Called from the hub's `paired_changed` forwarding.
pub fn set_device_lines<R: Runtime>(app: &AppHandle<R>, devices: &[DeviceLine]) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(build_menu(app, devices)?))?;
        let count = devices.len();
        tray.set_tooltip(Some(if count == 0 { "AxiHub".to_string() } else { format!("AxiHub · {count} paired") }))?;
    }
    Ok(())
}
