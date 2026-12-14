// vc_linux.rs — Virtual camera sink for Linux using a v4l2loopback device.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use v4l::video::Output;
use v4l::{Device, Format, FourCC};
use zune_jpeg::JpegDecoder;

static CAM_RUNNING: AtomicBool = AtomicBool::new(false);
static CAM_ACTIVE: AtomicBool = AtomicBool::new(false);
static CAM_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Frames pushed directly from sender.rs
pub enum IncomingFrame {
    Jpeg(Vec<u8>),
    RawBgr(Vec<u8>),
}

static LATEST_FRAME: Mutex<Option<IncomingFrame>> = Mutex::new(None);

/// How often the loop retries a loopback device that is not available yet.
const DEVICE_RETRY: Duration = Duration::from_millis(500);

pub fn is_cam_running() -> bool {
    CAM_RUNNING.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn cam_client_connected() -> bool {
    // v4l2loopback does not tell the writer whether a reader opened the device,
    // so report the virtual camera as connected while its loop is running.
    CAM_RUNNING.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn set_cam_active(active: bool) {
    CAM_ACTIVE.store(active, Ordering::Relaxed);
}

pub fn is_cam_active() -> bool {
    CAM_ACTIVE.load(Ordering::Relaxed)
}

/// Overwrites LATEST_FRAME with the latest payload sent by sender.rs
pub fn push_frame(frame: IncomingFrame) {
    *LATEST_FRAME.lock().unwrap() = Some(frame);
}

fn decode_to_rgb(jpeg_bytes: &[u8], width: u32, height: u32, out: &mut [u8]) -> bool {
    let mut decoder = JpegDecoder::new(jpeg_bytes);
    let Ok(pixels) = decoder.decode() else {
        return false;
    };
    let Some((dec_w, dec_h)) = decoder.dimensions() else {
        return false;
    };
    if dec_w as u32 != width || dec_h as u32 != height {
        return false;
    }
    out.copy_from_slice(&pixels);
    true
}

#[tauri::command]
pub async fn init_cam(on: bool, height: u32, width: u32) {
    println!("Cam Init {}", on);
    if on {
        if CAM_RUNNING.load(Ordering::Relaxed) {
            return;
        }
        CAM_RUNNING.store(true, Ordering::Relaxed);
        let handle = thread::spawn(move || {
            start_cam(height, width);
        });
        *CAM_THREAD.lock().unwrap() = Some(handle);
    } else {
        CAM_RUNNING.store(false, Ordering::Relaxed);
        // Take the handle out of the lock first, then wait for the loop to
        // finish off the UI thread: it can be inside a blocking device write
        // or a retry sleep, and joining it here froze the window on Stop and
        // on every resolution change.
        let handle = CAM_THREAD.lock().unwrap().take();
        if let Some(handle) = handle {
            let join = tauri::async_runtime::spawn_blocking(move || handle.join());
            // A stuck device write must not hold this command, and the
            // resolution change that waits for it, forever. A loop that is
            // still busy exits by itself once the write returns, and a new
            // loop retries a busy device, so nothing breaks.
            if tokio::time::timeout(Duration::from_secs(2), join)
                .await
                .is_err()
            {
                eprintln!("The camera loop did not stop in time; it will exit on its own");
            }
        }
    }
}

/// Returns every v4l2loopback video node found in /sys/class/video4linux.
///
/// Real capture devices live under /sys/devices/pci* or /sys/devices/platform*,
/// while v4l2loopback creates virtual devices under /sys/devices/virtual. The
/// sysfs check therefore finds the loopback device even when it is not
/// /dev/video0 and no card_label was set.
pub(crate) fn loopback_devices() -> Vec<PathBuf> {
    let mut devices = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/video4linux") else {
        return devices;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let node = Path::new("/dev").join(&name);
        let is_virtual = std::fs::canonicalize(entry.path())
            .map(|real| real.to_string_lossy().contains("/devices/virtual/"))
            .unwrap_or(false);
        if is_virtual && node.exists() {
            devices.push(node);
        }
    }
    devices.sort();
    devices
}

/// Picks the loopback device to write to. AWC_VIDEO_DEVICE overrides detection,
/// which helps when more than one loopback device exists.
fn resolve_device() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("AWC_VIDEO_DEVICE") {
        let path = PathBuf::from(path);
        if path.exists() {
            return Some(path);
        }
        eprintln!(
            "AWC_VIDEO_DEVICE points to {}, which does not exist; falling back to auto-detection",
            path.display()
        );
    }
    loopback_devices().into_iter().next()
}

/// Marks the open loopback fd as close-on-exec.
///
/// The v4l crate opens the device with O_RDWR|O_NONBLOCK and no O_CLOEXEC, so
/// every child process (adb for USB mode) inherits the camera fd. A leftover
/// adb server then keeps the device busy and the next AWC start cannot use it.
fn set_close_on_exec(path: &Path) {
    let Ok(target) = std::fs::canonicalize(path) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir("/proc/self/fd") else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(fd) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        if fd <= 2 {
            continue;
        }
        if std::fs::read_link(entry.path()).is_ok_and(|link| link == target) {
            unsafe {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
    }
}

fn start_cam(height: u32, width: u32) {
    println!("Cam loop started (linux)");

    // Open (or wait for) the loopback device without stopping the app. The
    // module can be loaded after AWC starts, so a missing device is retried.
    let mut warned = false;
    let mut dev = loop {
        if !CAM_RUNNING.load(Ordering::Relaxed) {
            return;
        }
        match resolve_device() {
            Some(path) => match Device::with_path(&path) {
                Ok(dev) => {
                    println!("Using v4l2loopback device {}", path.display());
                    set_close_on_exec(&path);
                    break dev;
                }
                Err(error) => {
                    if !warned {
                        eprintln!("Could not open {}: {error}", path.display());
                        warned = true;
                    }
                }
            },
            None => {
                if !warned {
                    eprintln!(
                        "No v4l2loopback device found. Load it with:\n  \
                         sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"AWC Virtual Cam\"\n\
                         If no video application is open, AWC keeps waiting for the device."
                    );
                    warned = true;
                }
            }
        }
        thread::sleep(DEVICE_RETRY);
    };

    // Use Output::format and Output::set_format explicitly to target
    // V4L2_BUF_TYPE_VIDEO_OUTPUT. This allows exclusive_caps=1 mode on
    // v4l2loopback without returning EINVAL.
    //
    // Another writer (an older AWC instance or ffmpeg) can hold the device for
    // a moment, so EBUSY is retried instead of stopping the camera.
    let fmt = loop {
        if !CAM_RUNNING.load(Ordering::Relaxed) {
            return;
        }
        let mut fmt = Output::format(&dev)
            .unwrap_or_else(|_| Format::new(width, height, FourCC::new(b"RGB3")));
        fmt.width = width;
        fmt.height = height;
        fmt.fourcc = FourCC::new(b"RGB3");
        match Output::set_format(&dev, &fmt) {
            Ok(fmt) => break fmt,
            Err(error) => {
                eprintln!(
                    "Waiting for the loopback device to be free (another program may use it): {error}"
                );
                thread::sleep(DEVICE_RETRY);
            }
        }
    };
    println!("Linux vcam format in use:\n{}", fmt);

    let mut rgb_frame = vec![0u8; (width * height * 3) as usize];
    let mut last_write_error: Option<Instant> = None;

    while CAM_RUNNING.load(Ordering::Relaxed) {
        let frame = LATEST_FRAME.lock().unwrap().take();
        let Some(frame) = frame else {
            thread::sleep(Duration::from_millis(5));
            continue;
        };

        match frame {
            IncomingFrame::Jpeg(jpeg_bytes) => {
                if !decode_to_rgb(&jpeg_bytes, width, height, &mut rgb_frame) {
                    continue;
                }
            }
            IncomingFrame::RawBgr(mut bgr_bytes) => {
                if bgr_bytes.len() != rgb_frame.len() {
                    continue;
                }
                // Convert BGR (from FFmpeg upstream) to RGB for v4l2loopback RGB3
                for chunk in bgr_bytes.chunks_exact_mut(3) {
                    chunk.swap(0, 2);
                }
                rgb_frame.copy_from_slice(&bgr_bytes);
            }
        }

        crate::flip::flip_in_place(&mut rgb_frame, width as usize, height as usize);
        if let Err(e) = dev.write_all(&rgb_frame) {
            // Log at most once every 2 seconds: a closed loopback device would
            // otherwise flood the console at 30 fps.
            if last_write_error.map_or(true, |at| at.elapsed() >= Duration::from_secs(2)) {
                eprintln!("Failed writing frame to v4l2loopback: {e:?}");
                last_write_error = Some(Instant::now());
            }
        }
    }
}
