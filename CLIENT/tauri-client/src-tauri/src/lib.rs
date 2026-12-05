// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
mod adb;
mod audio;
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

// #[tauri::command]
// fn greet(name: &str) -> String {
//     format!("Hello, {}! You've been greeted from Rust!", name)
// }

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            installer::init_installer,
            diagnostics::write_diagnostic_log,
            discovery::scan_mdns,
            discovery::scan_subnet,
            discovery::discover_devices,
            discovery::cancel_device_scan,
            flip::set_flip,
            adb::adb_get_devices,
            adb::adb_connect_device,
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
            sender::preview_frame_ack,
            sender::set_low_latency_mode,
            sender::set_rtsp_transport,
            sender::sender_latency_stats,
            audio::list_audio_devices,
            audio::set_audio_enabled,
            audio::set_audio_device,
            audio::set_audio_volume,
            audio::set_audio_muted,
            audio::set_audio_delay_ms,
            audio::audio_stats
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            adb::adb_kill_server(app_handle);
        }
    });
}
