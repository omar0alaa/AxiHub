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
//! - `screen`: Android screen mirroring and control with the bundled scrcpy and adb
//!   (`axihub-devicetools`), the Android clipboard worker, and the screen without debugging (`basic`).
//! - `phase3`: messages, calls (the call window and call sound), media, storage, network health,
//!   activity and the other additions of docs/10-phase3-contract.md.

mod autostart;
mod dev;
mod hub;
mod phase2;
mod phase3;
mod platform;
mod popout;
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

/// Debug builds started with `AXIHUB_DATA_DIR` are a test copy: they run beside the normal app
/// (no single-instance hand-over either way) and keep their window placement to themselves.
pub(crate) fn test_copy() -> bool {
    cfg!(debug_assertions) && std::env::var("AXIHUB_DATA_DIR").is_ok_and(|d| !d.trim().is_empty())
}

pub fn run() {
    let mut builder = tauri::Builder::default();
    if !test_copy() {
        // Must be registered first: a second launch hands over to this process and exits.
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                window::show_main(app);
            }))
            .plugin(
                tauri_plugin_window_state::Builder::default()
                    .with_state_flags(window_state_flags())
                    .build(),
            );
    }
    let app = builder
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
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
            // Phase 3 contract commands (docs/10-phase3-contract.md).
            phase3::commands::get_network_health,
            phase3::commands::get_last_clipboard_for,
            phase3::commands::list_remote_notification_apps,
            phase3::commands::get_phone_apps,
            phase3::commands::set_remote_notification_app_mode,
            phase3::commands::list_activity,
            phase3::commands::clear_activity,
            phase3::commands::add_activity,
            phase3::commands::list_sms_threads,
            phase3::commands::list_sms,
            phase3::commands::send_sms,
            phase3::commands::sms_mark_read,
            phase3::commands::list_sms_sims,
            phase3::commands::clear_sms_history,
            phase3::commands::get_sms_settings,
            phase3::commands::update_sms_settings,
            phase3::commands::list_calls,
            phase3::commands::call_action,
            phase3::commands::dial,
            phase3::commands::list_call_history,
            phase3::commands::list_media,
            phase3::commands::get_media,
            phase3::commands::media_command,
            phase3::commands::set_media_volume,
            phase3::commands::get_media_art,
            phase3::commands::get_storage_settings,
            phase3::commands::update_storage_settings,
            phase3::commands::storage_roots,
            phase3::commands::storage_list,
            phase3::commands::storage_thumbnail,
            phase3::commands::storage_fetch,
            phase3::commands::storage_open,
            phase3::commands::send_files_to,
            phase3::commands::list_screen_sessions,
            screen::basic::screen_session_start,
            screen::basic::screen_session_stop,
            // Phase 3 shell commands: calls by the best route, the call window, call sound.
            phase3::calls::call_control,
            phase3::calls::call_dial,
            phase3::calls::call_route,
            phase3::calls::callwin_hide,
            phase3::calls::callwin_resize,
            phase3::calls::callwin_set_suppressed,
            phase3::calls::callwin_open_main,
            phase3::calls::calls_silenced,
            phase3::calls::call_audio_state,
            phase3::calls::call_audio_start,
            phase3::calls::call_audio_setup,
            phase3::calls::call_audio_decline,
            phase3::calls::call_audio_forget,
            phase3::commands::firewall_rule,
            phase3::commands::get_close_action,
            phase3::commands::set_close_action,
            phase3::commands::open_bluetooth_settings,
            // Android screens (shell commands, not in the core's contract).
            screen::screen_state,
            screen::screen_fetch_tools,
            screen::screen_install_tools_file,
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
            // Live screens inside the app (embedded sessions over a local WebSocket).
            screen::live::screen_live_start,
            screen::live::screen_live_stop,
            screen::live::screen_live_list,
            screen::live::dev_live_bench_url,
            screen::live::dev_live_bench_channel,
            screen::live::dev_lab_report,
            screen::live::dev_cpu_times,
            screen::live::dev_open_screen_lab,
            screen::live::dev_lab_plan,
            // Pop-out windows: a device's live screen in its own window.
            popout::popout_open,
            popout::popout_focus,
            popout::popout_close,
            popout::popout_list,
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
            phase3::init(app.handle());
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
            // Debug builds only: open the screen lab at start (AXIHUB_OPEN_SCREEN_LAB=1, or an
            // automatic plan in AXIHUB_SCREEN_LAB_AUTO).
            #[cfg(debug_assertions)]
            if std::env::var_os("AXIHUB_OPEN_SCREEN_LAB").is_some() || std::env::var_os("AXIHUB_SCREEN_LAB_AUTO").is_some() {
                if let Err(e) = screen::live::open_lab(app.handle()) {
                    eprintln!("axihub: screen-lab: {e}");
                }
            }

            let started_at_login = std::env::args().any(|a| a == MINIMIZED_ARG);
            if !started_at_login {
                window::show_main(app.handle());
            }
            Ok(())
        })
        .manage(popout::PopoutState::default())
        .on_window_event(|window, event| {
            if window.label().starts_with(popout::LABEL_PREFIX) {
                if let WindowEvent::Destroyed = event {
                    popout::on_destroyed(window.app_handle(), window.label());
                }
                return;
            }
            if window.label() != window::MAIN {
                return;
            }
            match event {
                // Closing the window does what the user chose: hide it (the hub keeps running in the
                // tray) or quit. The first time, the window stays and asks.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let app = window.app_handle();
                    match phase3::system::load_prefs(app).close_action {
                        Some(phase3::system::CloseAction::Quit) => window::quit(app),
                        Some(phase3::system::CloseAction::Tray) => window::hide_main(app),
                        None => {
                            use tauri::Emitter;
                            let _ = app.emit_to(window::MAIN, phase3::events::SHELL_CLOSE_ASKED, ());
                        }
                    }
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
