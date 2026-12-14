use std::fs::{self, OpenOptions};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

/// A support log can be written at any time, so it is capped: when it passes
/// this size it is renamed and a fresh file is started.
const MAX_LOG_BYTES: u64 = 1_000_000;

#[tauri::command]
pub fn write_diagnostic_log(app: AppHandle, message: String) -> Result<String, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve app data directory: {error}"))?;
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create log directory: {error}"))?;

    let path = directory.join("virtual-camera-diagnostics.log");
    rotate_if_needed(&path);

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("Could not open diagnostic log: {error}"))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    writeln!(file, "{timestamp} {message}")
        .map_err(|error| format!("Could not write diagnostic log: {error}"))?;

    Ok(path.to_string_lossy().into_owned())
}

/// Moves an oversized log to `.1`, replacing the previous one.
///
/// A failed rename must not stop logging, so errors are only printed: the
/// append below still works, and the next call tries the rotation again.
fn rotate_if_needed(path: &std::path::Path) {
    let Ok(metadata) = fs::metadata(path) else {
        return;
    };
    if metadata.len() <= MAX_LOG_BYTES {
        return;
    }

    let previous = path.with_extension("log.1");
    if let Err(error) = fs::remove_file(&previous) {
        if error.kind() != std::io::ErrorKind::NotFound {
            eprintln!("Could not remove the old diagnostic log: {error}");
        }
    }
    if let Err(error) = fs::rename(path, &previous) {
        eprintln!("Could not rotate the diagnostic log: {error}");
    }
}
