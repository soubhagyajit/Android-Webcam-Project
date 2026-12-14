use std::{env, path::PathBuf, sync::Mutex};
use serde::Serialize;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};
use tokio::process::Command;

#[derive(Clone, Serialize, Debug)]
pub struct Device {
    id: String,
    model: String,
}

/// The extra USB forward that `adb_forward_port` made, if any.
///
/// It is kept here so the rule can be removed again when the phone
/// disconnects. The 8080 and 8554 rules are always removed by
/// `adb_disconnect_device`.
static EXTRA_FORWARD: Mutex<Option<(String, u16)>> = Mutex::new(None);

#[tauri::command]
pub async fn adb_get_devices(handle: AppHandle) -> Vec<Device> {
    let adb = adb_binary(&handle);
    let output = match Command::new(&adb).arg("devices").output().await {
        Ok(output) => output,
        Err(error) => {
            eprintln!(
                "Could not run {}: {error}. Install Android platform tools or add adb to PATH.",
                adb.display()
            );
            return Vec::new();
        }
    };
    let output_str = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    for line in output_str.lines().skip(1) {
        // Skip daemon notices ("* daemon started ...") and entries that are not
        // ready to use (offline, unauthorized, no permissions).
        if line.trim().is_empty() || line.starts_with('*') || !line.contains('\t') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let id = fields.next().unwrap_or("");
        let state = fields.next().unwrap_or("");
        if id.is_empty() || !state.eq_ignore_ascii_case("device") {
            continue;
        }
        let model = Command::new(&adb)
            .args(["-s", id, "shell", "getprop", "ro.product.model"])
            .output()
            .await
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_else(|_| "Android device".to_string());
        println!("Device: {}, Model: {}", id, model);
        devices.push(Device {
            id: id.to_string(),
            model,
        });
    }
    devices
}

#[tauri::command]
pub async fn adb_connect_device(
    handle: AppHandle,
    device_id: String,
    device_model: String,
) -> Result<String, String> {
    // Non-blocking disconnect call
    adb_disconnect_device(&handle, &device_id, &device_model).await?;

    let adb = adb_binary(&handle);

    // Async execution for 8080 forward
    let output_8080 = Command::new(&adb)
        .args(["-s", &device_id, "forward", "tcp:8080", "tcp:8080"])
        .output()
        .await
        .map_err(|e| format!("Failed to run ADB 8080 forward: {}", e))?;

    // Async execution for 8554 forward
    let output_8554 = Command::new(&adb)
        .args(["-s", &device_id, "forward", "tcp:8554", "tcp:8554"])
        .output()
        .await
        .map_err(|e| format!("Failed to run ADB 8554 forward: {}", e))?;

    if output_8080.status.success() && output_8554.status.success() {
        Ok(format!("Device {} is ready", device_model))
    } else {
        let err_8080 = String::from_utf8_lossy(&output_8080.stderr);
        let err_8554 = String::from_utf8_lossy(&output_8554.stderr);
        Err(format!(
            "Device {} not ready: {} {}",
            device_model, err_8080, err_8554
        ))
    }
}

/// Forwards one more phone port over USB.
///
/// The RTSP port is read from the phone's `/features` response, so it is not
/// known when the device is selected. Forwarding it here keeps the USB path
/// working if AWA ever reports a port other than 8554.
#[tauri::command]
pub async fn adb_forward_port(
    handle: AppHandle,
    device_id: String,
    port: u16,
) -> Result<String, String> {
    let adb = adb_binary(&handle);
    let spec = format!("tcp:{port}");
    let output = Command::new(&adb)
        .args(["-s", &device_id, "forward", &spec, &spec])
        .output()
        .await
        .map_err(|e| format!("Failed to run adb forward for port {port}: {e}"))?;
    if output.status.success() {
        if let Ok(mut slot) = EXTRA_FORWARD.lock() {
            *slot = Some((device_id, port));
        }
        Ok(format!("USB port {port} is ready"))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "Could not forward USB port {port}: {}",
            stderr.trim()
        ))
    }
}

/// Removes the extra USB forward made by `adb_forward_port`.
///
/// A missing rule counts as done, because adb drops the rules when the
/// phone is unplugged.
async fn remove_extra_forward(handle: &AppHandle) -> Result<(), String> {
    let entry = EXTRA_FORWARD
        .lock()
        .map(|mut slot| slot.take())
        .unwrap_or(None);
    let Some((device_id, port)) = entry else {
        return Ok(());
    };
    let adb = adb_binary(handle);
    let spec = format!("tcp:{port}");
    let output = Command::new(&adb)
        .args(["-s", &device_id, "forward", "--remove", &spec])
        .output()
        .await
        .map_err(|e| format!("Could not remove USB port {port}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("not found") {
        Ok(())
    } else {
        Err(format!("Could not remove USB port {port}: {}", stderr.trim()))
    }
}

#[tauri::command]
pub async fn adb_remove_forward(handle: AppHandle) -> Result<(), String> {
    remove_extra_forward(&handle).await
}

pub async fn adb_disconnect_device(
    handle: &AppHandle,
    device_id: &str,
    device_model: &str,
) -> Result<String, String> {
    let adb = adb_binary(handle);

    // Helper closure returning a Future
    let remove_port = |port: &'static str| {
        let adb_path = adb.clone();
        let dev_id = device_id.to_string();
        async move {
            let output = Command::new(&adb_path)
                .args(["-s", &dev_id, "forward", "--remove", port])
                .output()
                .await
                .map_err(|e| format!("ADB error: {}", e))?;

            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.contains("not found") {
                    Ok(()) // Ignore missing forwarding rule
                } else {
                    Err(stderr.to_string())
                }
            }
        }
    };

    // Run both port removal commands concurrently with tokio::join!
    let (res_8080, res_8554) = tokio::join!(remove_port("tcp:8080"), remove_port("tcp:8554"));

    // Drop the port forwarded from the phone's /features answer too.
    if let Err(error) = remove_extra_forward(handle).await {
        eprintln!("{error}");
    }

    match (res_8080, res_8554) {
        (Ok(_), Ok(_)) => Ok(format!("Device {} is disconnected", device_model)),
        (Err(e1), Err(e2)) => Err(format!("Failed to disconnect {}: {}; {}", device_model, e1, e2)),
        (Err(e), _) | (_, Err(e)) => Err(format!("Failed to disconnect {}: {}", device_model, e)),
    }
}

pub fn adb_kill_server(handle: &AppHandle) {
    let adb = adb_binary(handle);
    match std::process::Command::new(adb).arg("kill-server").output() {
        Ok(output) if output.status.success() => println!("ADB server stopped"),
        Ok(output) => eprintln!(
            "Could not stop ADB server: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => eprintln!("Could not run adb kill-server: {error}"),
    }
}

/// Locates the adb executable.
///
/// Windows ships adb as a bundled resource. Linux (and macOS) users install adb
/// with the platform tools package, so a bundled copy is used only when one was
/// added to the resources; otherwise adb is taken from PATH.
fn adb_binary(handle: &AppHandle) -> PathBuf {
    if cfg!(target_os = "windows") {
        return get_file_path(handle, "adb/adb.exe");
    }
    let bundled = get_file_path(handle, "adb/adb");
    if bundled.exists() {
        bundled
    } else {
        PathBuf::from("adb")
    }
}

fn get_file_path(handle: &AppHandle, file: &str) -> PathBuf {
    if cfg!(debug_assertions) {
        let base = env::current_exe().unwrap().parent().unwrap().to_path_buf();
        return base.join(file);
    } else {
        handle
            .path()
            .resolve(file, BaseDirectory::Resource)
            .unwrap_or_else(|_| PathBuf::from(file))
    }
}
