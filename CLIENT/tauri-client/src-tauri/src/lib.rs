// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
mod adb;
mod diagnostics;
mod discovery;
mod flip;
mod installer;
mod mjpeg;
mod sender;

#[cfg(target_os = "windows")]
#[path = "vc_windows.rs"]
mod vc;

#[cfg(target_os = "linux")]
#[path = "vc_linux.rs"]
mod vc;

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

/// Set when the tray icon exists. Closing the window only hides it while the
/// tray is there, so the user can always bring the window back.
static TRAY_READY: AtomicBool = AtomicBool::new(false);

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

mod tray {
    use super::TRAY_READY;
    use std::sync::atomic::Ordering;

    /// True when the tray icon exists, so the window may be hidden instead of
    /// closed without leaving the user a way back. Commands live in a module
    /// because a command in the crate root clashes with the handler macro.
    #[tauri::command]
    pub fn tray_available() -> bool {
        TRAY_READY.load(Ordering::Acquire)
    }
}

fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show AWC", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("awc")
        .tooltip("AWC")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    TRAY_READY.store(true, Ordering::Release);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Must be the first plugin. It also makes a second launch a way back
        // to a window that is hidden in the tray, or hidden on a desktop where
        // the tray icon does not show at all.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // A missing tray (for example GNOME without the indicator
            // extension) must not stop the app from starting.
            if let Err(error) = build_tray(app.handle()) {
                eprintln!("Could not create the tray icon: {error}");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // The windows are closed by the user, but the camera must keep
                // running: hide the window and leave the feed alone.
                if TRAY_READY.load(Ordering::Acquire) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            tray::tray_available,
            installer::init_installer,
            diagnostics::write_diagnostic_log,
            discovery::scan_mdns,
            discovery::scan_subnet,
            discovery::discover_devices,
            discovery::cancel_device_scan,
            flip::set_flip,
            adb::adb_get_devices,
            adb::adb_connect_device,
            adb::adb_forward_port,
            adb::adb_remove_forward,
            vc::init_cam,
            vc::cam_client_connected,
            vc::set_cam_active,
            sender::set_hw_decode_enabled,
            sender::start_sender,
            sender::stop_sender,
            sender::sender_is_running,
            sender::sender_is_stopping,
            sender::sender_decoder_mode,
            sender::sender_last_end_reason,
            sender::sender_stats,
            sender::refresh_preview_channel,
            sender::set_preview_enabled,
            sender::preview_frame_ack
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            adb::adb_kill_server(app_handle);
        }
    });
}
