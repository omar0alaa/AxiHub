//! AxiHub desktop shell.
//!
//! The process lives in the system tray. The window is a view onto it: closing
//! the window hides it, and only "Quit" from the tray menu ends the process.
//!
//! Modules:
//! - `window`: showing, focusing and hiding the main window.
//! - `tray`: the tray icon and its menu.
//! - `autostart`: start at login, through tauri-plugin-autostart.
//! - `hub`: the shared core, its contract commands, event forwarding, and a clean shutdown.
//! - `platform`: phase 2 platform pieces (clipboard, system notifications, files, ring, links),
//!   each working on its own, Windows now and Linux beside it.
//! - `phase2`: phase 2 contract commands, the seam where the core's calls go, and the handlers
//!   that turn core events into platform actions.
//! - `dev`: the developer panel's commands (debug builds).
//! - `screen`: phase 3, Android screen mirroring and control with the bundled scrcpy and adb
//!   (`axihub-devicetools`), and the Android clipboard worker.

mod autostart;
mod dev;
mod hub;
mod phase2;
mod platform;
mod screen;
mod tray;
mod window;

use tauri::{DragDropEvent, Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;

/// Passed by the login item, so a start at login stays in the tray.
pub const MINIMIZED_ARG: &str = "--minimized";

/// Window properties remembered between runs. Visibility is left out on
/// purpose: the app decides that itself (shown on a normal start, tray only at login).
fn window_state_flags() -> StateFlags {
    StateFlags::all() & !StateFlags::VISIBLE
}

pub fn run() {
    let app = tauri::Builder::default()
        // Must be registered first: a second launch hands over to this process and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::show_main(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_flags())
                .build(),
        )
        // Used from Rust only (pickers, "show in folder", opening links); the UI has no direct access.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            backend_available,
            hub::get_self,
            hub::list_paired,
            hub::list_nearby,
            hub::set_pairing_open,
            hub::get_pairing_open,
            hub::pair_with_nearby,
            hub::create_pairing_offer,
            hub::cancel_pairing_offer,
            hub::accept_pairing_token,
            hub::confirm_pairing,
            hub::cancel_pairing,
            hub::list_pairing_sessions,
            hub::unpair,
            hub::set_capability_enabled,
            hub::ping,
            hub::get_settings,
            hub::update_settings,
            hub::export_logs,
            hub::recent_logs,
            // Phase 2 contract commands.
            phase2::commands::send_clipboard,
            phase2::commands::get_clipboard_settings,
            phase2::commands::update_clipboard_settings,
            phase2::commands::get_last_clipboard,
            phase2::commands::list_notifications,
            phase2::commands::list_notification_history_apps,
            phase2::commands::notification_action,
            phase2::commands::notification_dismiss,
            phase2::commands::get_notification_icon,
            phase2::commands::notification_icon_url,
            phase2::commands::clear_notification_history,
            phase2::commands::get_notification_settings,
            phase2::commands::update_notification_settings,
            phase2::commands::send_files,
            phase2::commands::accept_transfer,
            phase2::commands::decline_transfer,
            phase2::commands::cancel_transfer,
            phase2::commands::list_transfers,
            phase2::commands::clear_finished_transfers,
            phase2::commands::get_file_settings,
            phase2::commands::update_file_settings,
            phase2::commands::send_link,
            phase2::commands::ring,
            phase2::commands::stop_ring,
            // Shell commands.
            phase2::commands::pick_files,
            phase2::commands::pick_folder,
            phase2::commands::reveal_path,
            phase2::commands::open_folder,
            phase2::commands::default_receive_dir,
            phase2::commands::open_link,
            phase2::commands::stop_local_ring,
            phase2::commands::dev_tools_available,
            // Phase 3: Android screens (shell commands, not in the core's contract).
            screen::screen_state,
            screen::screen_fetch_tools,
            screen::screen_update_settings,
            screen::screen_replace_adb_server,
            screen::screen_discover,
            screen::screen_pair,
            screen::screen_connect,
            screen::screen_assign,
            screen::screen_forget,
            screen::screen_start,
            screen::screen_stop,
            screen::screen_set_input_mode,
            screen::screen_set_options,
            screen::screen_show_window,
            screen::screen_worker_start,
            screen::screen_worker_stop,
            screen::screen_worker_check,
            screen::screen_wireless_check,
            screen::screen_wireless_grant,
            // Developer panel (debug builds).
            dev::dev_clipboard_watch,
            dev::dev_clipboard_read,
            dev::dev_clipboard_apply_text,
            dev::dev_clipboard_apply_image,
            dev::dev_notify_show,
            dev::dev_notify_withdraw,
            dev::dev_ring,
            dev::dev_last_drop,
        ])
        .setup(|app| {
            tray::create(app.handle())?;
            phase2::init(app.handle());
            screen::init(app.handle());
            hub::start(app.handle());

            // Debug builds only: quit through the normal Quit path after N seconds, so a test can
            // check that exit closes the core gracefully without clicking the tray menu.
            #[cfg(debug_assertions)]
            if let Some(secs) = std::env::var("AXIHUB_TEST_QUIT_AFTER_SECS").ok().and_then(|v| v.parse::<u64>().ok()) {
                let app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
                    window::quit(&app);
                });
            }

            let started_at_login = std::env::args().any(|a| a == MINIMIZED_ARG);
            if !started_at_login {
                window::show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != window::MAIN {
                return;
            }
            match event {
                // Closing the window hides it; the hub keeps running in the tray.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    window::hide_main(window.app_handle());
                }
                // The UI handles drops itself (it knows which device is under the pointer); the
                // shell records them for the developer panel.
                WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                    let paths = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                    phase2::on_files_dropped(window.app_handle(), paths);
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build the AxiHub app");

    app.run(|app, event| {
        // Keeps the app alive when the last window goes away, and closes the core before a real exit.
        hub::on_exit_requested(app, &event);
    });
}

/// Whether the real hub backend (the shared core) is available in this build.
///
/// The UI asks this at start-up unless it was built for the mock (`VITE_HUB_BACKEND=mock`).
/// Always true here: the core is part of this build.
#[tauri::command]
fn backend_available() -> bool {
    hub::CORE_WIRED
}
