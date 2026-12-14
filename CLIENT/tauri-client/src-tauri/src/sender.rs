// sender.rs — middleman between the phone stream and vc.rs / UI preview.

use crate::mjpeg::{self, MjpegEnd};
use crate::vc::{cam_client_connected, is_cam_active, is_cam_running, push_frame, IncomingFrame};
use ffmpeg_next as ff;
use ffmpeg_sys_next as ffi;
use image::{ImageFormat, RgbImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::ipc::{Channel, InvokeResponseBody};

static SENDER_RUNNING: AtomicBool = AtomicBool::new(false);
static SENDER_STOPPING: AtomicBool = AtomicBool::new(false);
static SENDER_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static PREVIEW_FRAME_PENDING: AtomicU32 = AtomicU32::new(0);
static PREVIEW_PENDING_SINCE_MS: AtomicU64 = AtomicU64::new(0);
static NEXT_PREVIEW_FRAME_ID: AtomicU32 = AtomicU32::new(1);
static PREVIEW_ENABLED: AtomicBool = AtomicBool::new(false);
static LAST_SENDER_END_REASON: Mutex<String> = Mutex::new(String::new());
const DECODER_NONE: u8 = 0;
const DECODER_STARTING: u8 = 1;
const DECODER_HARDWARE: u8 = 2;
const DECODER_SOFTWARE: u8 = 3;
static DECODER_MODE: AtomicU8 = AtomicU8::new(DECODER_NONE);

static HW_DECODE_ENABLED: AtomicBool = AtomicBool::new(true);
static HW_DECODE_FAILED_THIS_SESSION: AtomicBool = AtomicBool::new(false);

static CLIENT_FRAMES: AtomicU64 = AtomicU64::new(0);
static CLIENT_BYTES_RECEIVED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct CpuSnapshot {
    busy: u64,
    total: u64,
}

#[derive(Clone, Copy)]
struct MetricsSample {
    at: Instant,
    frames: u64,
    bytes: u64,
}

static LAST_CPU_SNAPSHOT: Mutex<Option<CpuSnapshot>> = Mutex::new(None);
static LAST_METRICS_SAMPLE: Mutex<Option<MetricsSample>> = Mutex::new(None);

#[derive(Serialize)]
pub struct SenderStats {
    client_cpu_percent: Option<f32>,
    client_temperature_c: Option<f32>,
    client_fps: Option<f32>,
    client_rx_mbps: Option<f32>,
}

#[tauri::command]
pub fn sender_stats() -> SenderStats {
    let client_cpu_percent = current_cpu_snapshot().and_then(|current| {
        let mut previous = LAST_CPU_SNAPSHOT.lock().unwrap();
        let result = previous.and_then(|old| {
            let total_delta = current.total.saturating_sub(old.total);
            let busy_delta = current.busy.saturating_sub(old.busy);
            (total_delta > 0).then(|| (busy_delta as f32 / total_delta as f32 * 100.0).clamp(0.0, 100.0))
        });
        *previous = Some(current);
        result
    });

    let (client_fps, client_rx_mbps) = if SENDER_RUNNING.load(Ordering::Acquire) {
        let now = Instant::now();
        let frames = CLIENT_FRAMES.load(Ordering::Relaxed);
        let bytes = CLIENT_BYTES_RECEIVED.load(Ordering::Relaxed);
        let mut previous = LAST_METRICS_SAMPLE.lock().unwrap();
        let rates = previous.and_then(|old| {
            let seconds = now.duration_since(old.at).as_secs_f32();
            (seconds > 0.0).then(|| (
                frames.saturating_sub(old.frames) as f32 / seconds,
                bytes.saturating_sub(old.bytes) as f32 * 8.0 / seconds / 1_000_000.0,
            ))
        });
        *previous = Some(MetricsSample { at: now, frames, bytes });
        rates.map_or((None, None), |(fps, mbps)| (Some(fps), Some(mbps)))
    } else {
        *LAST_METRICS_SAMPLE.lock().unwrap() = None;
        (None, None)
    };

    SenderStats {
        client_cpu_percent,
        client_temperature_c: client_temperature_c(),
        client_fps,
        client_rx_mbps,
    }
}

#[cfg(windows)]
#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

#[cfg(windows)]
impl FileTime {
    fn value(&self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
}

#[cfg(windows)]
fn current_cpu_snapshot() -> Option<CpuSnapshot> {
    let mut idle = FileTime { low: 0, high: 0 };
    let mut kernel = FileTime { low: 0, high: 0 };
    let mut user = FileTime { low: 0, high: 0 };
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let total = kernel.value().saturating_add(user.value());
    Some(CpuSnapshot { busy: total.saturating_sub(idle.value()), total })
}

#[cfg(target_os = "linux")]
fn current_cpu_snapshot() -> Option<CpuSnapshot> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let line = stat.lines().find(|line| line.starts_with("cpu "))?;
    let values: Vec<u64> = line.split_whitespace().skip(1).filter_map(|value| value.parse().ok()).collect();
    if values.len() < 4 { return None; }
    let total = values.iter().copied().sum::<u64>();
    let idle = values[3].saturating_add(values.get(4).copied().unwrap_or(0));
    Some(CpuSnapshot { busy: total.saturating_sub(idle), total })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn current_cpu_snapshot() -> Option<CpuSnapshot> { None }

/// Ranks a thermal zone by how likely it reports the CPU package.
///
/// The first zone is often `acpitz`, which shows the case, not the CPU, so
/// the zone name matters more than the order in /sys/class/thermal.
#[cfg(target_os = "linux")]
fn thermal_zone_score(kind: &str) -> u8 {
    let kind = kind.trim().to_ascii_lowercase();
    if kind == "x86_pkg_temp" || kind == "coretemp" || kind == "cpu_thermal" {
        3
    } else if kind.contains("cpu") || kind.contains("pkg") || kind.contains("soc") {
        2
    } else if kind == "acpitz" || kind.starts_with("int3400") {
        // Reported last: these are case and controller sensors.
        0
    } else {
        1
    }
}

#[cfg(target_os = "linux")]
fn client_temperature_c() -> Option<f32> {
    let zones = std::fs::read_dir("/sys/class/thermal").ok()?;
    let mut readings: Vec<(u8, f32)> = zones
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("thermal_zone"))
        .filter_map(|entry| {
            let raw = std::fs::read_to_string(entry.path().join("temp")).ok()?;
            let value: f32 = raw.trim().parse().ok()?;
            let value = if value.abs() > 1000.0 { value / 1000.0 } else { value };
            if !(0.0..=150.0).contains(&value) {
                return None;
            }
            let kind = std::fs::read_to_string(entry.path().join("type")).unwrap_or_default();
            Some((thermal_zone_score(&kind), value))
        })
        .collect();
    readings.sort_by(|a, b| b.0.cmp(&a.0));
    readings.first().map(|(_, value)| *value)
}

#[cfg(not(target_os = "linux"))]
fn client_temperature_c() -> Option<f32> { None }

#[tauri::command]
pub fn sender_is_running() -> bool {
    SENDER_RUNNING.load(Ordering::Acquire)
}

#[tauri::command]
pub fn sender_is_stopping() -> bool {
    SENDER_STOPPING.load(Ordering::Acquire)
}

#[tauri::command]
pub fn sender_decoder_mode() -> String {
    match DECODER_MODE.load(Ordering::Acquire) {
        DECODER_STARTING => "starting",
        DECODER_HARDWARE => "hardware",
        DECODER_SOFTWARE => "software",
        _ => "none",
    }
    .to_string()
}

#[tauri::command]
pub fn sender_last_end_reason() -> String {
    LAST_SENDER_END_REASON.lock().unwrap().clone()
}

fn set_sender_end_reason(reason: impl Into<String>) {
    *LAST_SENDER_END_REASON.lock().unwrap() = reason.into();
}

static mut HW_PIX_FMT: ffi::AVPixelFormat = ffi::AVPixelFormat::AV_PIX_FMT_NONE;

struct UiFrame {
    bgr_data: Vec<u8>,
    width: u32,
    height: u32,
}

fn send_preview_frame(channel: &Channel<InvokeResponseBody>, jpeg: &[u8]) {
    if !PREVIEW_ENABLED.load(Ordering::Acquire) {
        return;
    }

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let pending = PREVIEW_FRAME_PENDING.load(Ordering::Acquire);
    let pending_since = PREVIEW_PENDING_SINCE_MS.load(Ordering::Relaxed);
    if pending != 0 && now_ms.saturating_sub(pending_since) > 1500 {
        let _ =
            PREVIEW_FRAME_PENDING.compare_exchange(pending, 0, Ordering::AcqRel, Ordering::Relaxed);
    }

    let frame_id = NEXT_PREVIEW_FRAME_ID.fetch_add(1, Ordering::Relaxed).max(1);
    if PREVIEW_FRAME_PENDING
        .compare_exchange(0, frame_id, Ordering::AcqRel, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    PREVIEW_PENDING_SINCE_MS.store(now_ms, Ordering::Release);

    // Prefix the binary JPEG with a small sequence id so an acknowledgement
    // from an older connection cannot release a newer frame.
    let mut payload = Vec::with_capacity(4 + jpeg.len());
    payload.extend_from_slice(&frame_id.to_le_bytes());
    payload.extend_from_slice(jpeg);
    if channel.send(InvokeResponseBody::Raw(payload)).is_err() {
        let _ = PREVIEW_FRAME_PENDING.compare_exchange(
            frame_id,
            0,
            Ordering::AcqRel,
            Ordering::Relaxed,
        );
        PREVIEW_PENDING_SINCE_MS.store(0, Ordering::Release);
    }
}

#[tauri::command]
pub fn preview_frame_ack(frame_id: u32) {
    if PREVIEW_FRAME_PENDING
        .compare_exchange(frame_id, 0, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        PREVIEW_PENDING_SINCE_MS.store(0, Ordering::Release);
    }
}

#[tauri::command]
pub fn refresh_preview_channel() {
    PREVIEW_FRAME_PENDING.store(0, Ordering::Release);
    PREVIEW_PENDING_SINCE_MS.store(0, Ordering::Release);
}

#[tauri::command]
pub fn set_preview_enabled(enabled: bool) {
    PREVIEW_ENABLED.store(enabled, Ordering::Release);
    refresh_preview_channel();
}

/// The preview is a small element in the window, so encoding the full frame
/// only wasted CPU and memory. The virtual camera still gets full size.
const PREVIEW_MAX_WIDTH: u32 = 640;

/// Converts a BGR frame to RGB and shrinks it in one pass.
///
/// Sampling every n-th pixel is enough for a 640 px preview and much cheaper
/// than converting the full frame and then resizing it.
fn preview_rgb(bgr: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    if width <= PREVIEW_MAX_WIDTH {
        let mut rgb = Vec::with_capacity(bgr.len());
        for chunk in bgr.chunks_exact(3) {
            rgb.extend_from_slice(&[chunk[2], chunk[1], chunk[0]]);
        }
        return (rgb, width, height);
    }

    let out_width = PREVIEW_MAX_WIDTH;
    let out_height = ((height as u64 * PREVIEW_MAX_WIDTH as u64 / width as u64).max(1)) as u32;
    let mut rgb = Vec::with_capacity((out_width * out_height * 3) as usize);
    for y in 0..out_height {
        let src_y = (y as u64 * height as u64 / out_height as u64) as u32;
        for x in 0..out_width {
            let src_x = (x as u64 * width as u64 / out_width as u64) as u32;
            let index = ((src_y * width + src_x) * 3) as usize;
            if let Some(pixel) = bgr.get(index..index + 3) {
                rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
        }
    }
    (rgb, out_width, out_height)
}

fn spawn_ui_encoder(channel: Channel<InvokeResponseBody>) -> SyncSender<UiFrame> {
    let (tx, rx) = sync_channel::<UiFrame>(1);

    thread::spawn(move || {
        let mut last_emit = Instant::now();

        while let Ok(frame) = rx.recv() {
            if !PREVIEW_ENABLED.load(Ordering::Acquire) {
                continue;
            }

            if last_emit.elapsed() < Duration::from_millis(66) {
                continue;
            }

            let (rgb_bytes, width, height) =
                preview_rgb(&frame.bgr_data, frame.width, frame.height);

            if let Some(img_buffer) = RgbImage::from_raw(width, height, rgb_bytes) {
                let mut jpeg_bytes = Cursor::new(Vec::new());
                if img_buffer
                    .write_to(&mut jpeg_bytes, ImageFormat::Jpeg)
                    .is_ok()
                {
                    let jpeg = jpeg_bytes.into_inner();
                    send_preview_frame(&channel, &jpeg);
                    last_emit = Instant::now();
                }
            }
        }
    });

    tx
}

#[tauri::command]
pub fn set_hw_decode_enabled(enabled: bool) {
    HW_DECODE_ENABLED.store(enabled, Ordering::Relaxed);
    println!(
        "sender: hardware decode {}",
        if enabled { "enabled" } else { "disabled" }
    );
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StreamSource {
    Mjpeg,
    Rtsp,
}

#[tauri::command]
pub fn start_sender(
    source: StreamSource,
    url: String,
    on_frame: Channel<InvokeResponseBody>,
) -> bool {
    println!("sender: starting stream from {} at {}", source as u8, url);
    if SENDER_RUNNING.load(Ordering::Relaxed) || SENDER_STOPPING.load(Ordering::Acquire) {
        return false;
    }
    DECODER_MODE.store(
        if source == StreamSource::Rtsp { DECODER_STARTING } else { DECODER_NONE },
        Ordering::Release,
    );
    SENDER_RUNNING.store(true, Ordering::Relaxed);
    CLIENT_FRAMES.store(0, Ordering::Relaxed);
    CLIENT_BYTES_RECEIVED.store(0, Ordering::Relaxed);
    *LAST_METRICS_SAMPLE.lock().unwrap() = None;
    set_sender_end_reason("running");
    PREVIEW_FRAME_PENDING.store(0, Ordering::Relaxed);
    PREVIEW_PENDING_SINCE_MS.store(0, Ordering::Relaxed);
    HW_DECODE_FAILED_THIS_SESSION.store(false, Ordering::Relaxed);

    let handle = thread::spawn(move || {
        // A panic inside the stream code would leave SENDER_RUNNING set, and
        // the client would wait forever for a feed that no longer exists.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match source {
            StreamSource::Mjpeg => run_mjpeg(on_frame, url),
            StreamSource::Rtsp => run_rtsp(on_frame, url),
        }));
        if result.is_err() {
            eprintln!("sender: stream thread stopped after an internal error");
            set_sender_end_reason("Stream stopped after an internal error");
            SENDER_RUNNING.store(false, Ordering::Release);
            DECODER_MODE.store(DECODER_NONE, Ordering::Release);
            PREVIEW_FRAME_PENDING.store(0, Ordering::Relaxed);
            PREVIEW_PENDING_SINCE_MS.store(0, Ordering::Relaxed);
        }
    });
    *SENDER_THREAD.lock().unwrap() = Some(handle);
    true
}

#[tauri::command]
pub fn stop_sender() {
    SENDER_RUNNING.store(false, Ordering::Relaxed);
    DECODER_MODE.store(DECODER_NONE, Ordering::Release);
    set_sender_end_reason("stop requested by client");
    PREVIEW_FRAME_PENDING.store(0, Ordering::Relaxed);
    PREVIEW_PENDING_SINCE_MS.store(0, Ordering::Relaxed);
    if SENDER_STOPPING.swap(true, Ordering::AcqRel) {
        return;
    }

    // FIX 1: Offload thread join to background worker so Tauri's main UI thread never blocks
    thread::spawn(|| {
        if let Some(handle) = SENDER_THREAD.lock().unwrap().take() {
            let _ = handle.join();
        }
        SENDER_STOPPING.store(false, Ordering::Release);
    });
}

// --- MJPEG path ---

fn run_mjpeg(on_frame: Channel<InvokeResponseBody>, url: String) {
    DECODER_MODE.store(DECODER_NONE, Ordering::Release);
    println!("sender: connecting to MJPEG at {url}");

    // The MJPEG response is a long-lived stream, so there is deliberately no
    // overall request timeout (it would cut the feed periodically). mjpeg.rs
    // bounds every individual wait instead: Stop is noticed within ~500 ms and
    // a feed that goes silent for several seconds ends with a reason, rather
    // than leaving this thread stuck in a read and wedging stop_sender().
    let mut last_preview_emit = Instant::now() - Duration::from_millis(66);

    let end = tauri::async_runtime::block_on(mjpeg::run_session(
        &url,
        || SENDER_RUNNING.load(Ordering::Relaxed),
        |jpeg| {
            CLIENT_FRAMES.fetch_add(1, Ordering::Relaxed);
            CLIENT_BYTES_RECEIVED.fetch_add(jpeg.len() as u64, Ordering::Relaxed);
            if is_cam_running() && is_cam_active() && cam_client_connected() {
                push_frame(IncomingFrame::Jpeg(jpeg.clone()));
            }

            // Keep the preview rate bounded; the acknowledgement also ensures
            // at most one full-size frame is in flight to the WebView.
            if last_preview_emit.elapsed() >= Duration::from_millis(66) {
                send_preview_frame(&on_frame, &jpeg);
                last_preview_emit = Instant::now();
            }
        },
    ));

    match end {
        MjpegEnd::Stopped => set_sender_end_reason("stop requested by client"),
        MjpegEnd::Ended => {
            println!("sender: MJPEG stream ended");
            set_sender_end_reason("MJPEG response ended");
        }
        MjpegEnd::Failed(reason) => {
            println!("sender: MJPEG stream failed: {reason}");
            set_sender_end_reason(reason);
        }
    }
    SENDER_RUNNING.store(false, Ordering::Release);
}

// --- RTSP path ---

unsafe extern "C" fn get_hw_format(
    _ctx: *mut ffi::AVCodecContext,
    pix_fmts: *const ffi::AVPixelFormat,
) -> ffi::AVPixelFormat {
    let mut p = pix_fmts;
    unsafe {
        while *p != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
            if *p == HW_PIX_FMT {
                return *p;
            }
            p = p.add(1);
        }
    }
    ffi::AVPixelFormat::AV_PIX_FMT_NONE
}

fn hwaccel_name(hwaccel_type: ffi::AVHWDeviceType) -> &'static str {
    match hwaccel_type {
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI => "VAAPI",
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA => "NVIDIA NVDEC/CUDA",
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA => "D3D11VA",
        _ => "hardware",
    }
}

/// Attaches a hardware decoder to a context that is not open yet.
///
/// The context must be configured before `decoder().video()` opens the codec:
/// FFmpeg reads `hw_device_ctx` and `get_format` during `avcodec_open2`, so
/// setting them afterwards has no effect.
unsafe fn try_attach_hw(
    context: &mut ff::codec::context::Context,
    decoder_codec: &ff::Codec,
    hwaccel_type: ffi::AVHWDeviceType,
) -> Result<(), String> {
    let mut i = 0;
    let mut matched_fmt: Option<ffi::AVPixelFormat> = None;
    loop {
        let config = ffi::avcodec_get_hw_config(decoder_codec.as_ptr(), i);
        if config.is_null() {
            break;
        }
        let cfg = *config;
        if (cfg.methods & ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32) != 0
            && cfg.device_type == hwaccel_type
        {
            matched_fmt = Some(cfg.pix_fmt);
            break;
        }
        i += 1;
    }

    let Some(fmt) = matched_fmt else {
        return Err(format!(
            "{} is not available for this decoder",
            hwaccel_name(hwaccel_type)
        ));
    };

    let mut hw_device_ctx: *mut ffi::AVBufferRef = ptr::null_mut();
    let ret = ffi::av_hwdevice_ctx_create(
        &mut hw_device_ctx,
        hwaccel_type,
        ptr::null(),
        ptr::null_mut(),
        0,
    );
    if ret < 0 {
        return Err(format!(
            "{} device initialization failed (FFmpeg error {ret})",
            hwaccel_name(hwaccel_type)
        ));
    }

    let hw_device_ref = ffi::av_buffer_ref(hw_device_ctx);
    ffi::av_buffer_unref(&mut hw_device_ctx);
    if hw_device_ref.is_null() {
        return Err(format!(
            "{} device reference creation failed",
            hwaccel_name(hwaccel_type)
        ));
    }

    HW_PIX_FMT = fmt;
    let ctx_ptr = context.as_mut_ptr();
    (*ctx_ptr).hw_device_ctx = hw_device_ref;
    (*ctx_ptr).get_format = Some(get_hw_format);
    Ok(())
}

struct RtspOpenError {
    message: String,
    /// True when a retry cannot help, for example a stream without video.
    fatal: bool,
}

fn open_rtsp_stream(
    url: &str,
    use_hw: &mut bool,
) -> Result<
    (
        ff::format::context::Input,
        usize,
        ff::decoder::Video,
        Option<ffi::AVHWDeviceType>,
    ),
    RtspOpenError,
> {
    let mut opts = ff::Dictionary::new();

    opts.set("rtsp_transport", "tcp");

    // FIX 3: 2-second socket timeout (in microseconds) so FFmpeg breaks out on
    // drop. FFmpeg 7 removed `stimeout` in favour of `timeout`; passing the old
    // name makes avformat_open_input fail with "Option not found" on Linux.
    opts.set("timeout", "2000000");

    let ictx = ff::format::input_with_dictionary(url, opts).map_err(|error| RtspOpenError {
        message: format!("could not open the phone stream: {error}"),
        fatal: false,
    })?;

    let video_stream = ictx
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| RtspOpenError {
            message: "the phone stream has no video track".to_string(),
            fatal: true,
        })?;
    let video_stream_index = video_stream.index();
    let codec_params = video_stream.parameters();

    let decoder_codec = ff::decoder::find(codec_params.id()).ok_or_else(|| RtspOpenError {
        message: "no decoder is available for the phone video format".to_string(),
        fatal: true,
    })?;

    let mut context = ff::codec::context::Context::from_parameters(codec_params).map_err(|error| {
        RtspOpenError {
            message: format!("could not read the phone video parameters: {error}"),
            fatal: true,
        }
    })?;

    // Linux laptops usually expose VAAPI; NVIDIA uses CUDA. Windows keeps the
    // D3D11 path. The decoder must be configured before it is opened below.
    #[cfg(target_os = "linux")]
    let candidates = [
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
    ];
    #[cfg(not(target_os = "linux"))]
    let candidates = [
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
    ];

    let mut active_hwaccel = None;
    if *use_hw {
        for hwaccel_type in candidates {
            match unsafe { try_attach_hw(&mut context, &decoder_codec, hwaccel_type) } {
                Ok(()) => {
                    active_hwaccel = Some(hwaccel_type);
                    break;
                }
                Err(reason) => println!("sender: {reason}"),
            }
        }
        if active_hwaccel.is_none() {
            println!("sender: no supported hardware decoder found; using software this run");
            *use_hw = false;
        }
    }

    let decoder = context.decoder().video().map_err(|error| RtspOpenError {
        message: format!("could not open the video decoder: {error}"),
        fatal: true,
    })?;

    Ok((ictx, video_stream_index, decoder, active_hwaccel))
}

fn run_rtsp(on_frame: Channel<InvokeResponseBody>, url: String) {
    if let Err(error) = ff::init() {
        eprintln!("sender: FFmpeg init failed: {error}");
        set_sender_end_reason(format!("FFmpeg init failed: {error}"));
        SENDER_RUNNING.store(false, Ordering::Release);
        DECODER_MODE.store(DECODER_NONE, Ordering::Release);
        return;
    }
    let mut use_hw = HW_DECODE_ENABLED.load(Ordering::Relaxed)
        && !HW_DECODE_FAILED_THIS_SESSION.load(Ordering::Relaxed);

    // The converter is tied to one input format and size, so it is rebuilt
    // when the phone changes either of them mid-stream.
    struct Scaler {
        context: ff::software::scaling::Context,
        format: ff::format::Pixel,
        width: u32,
        height: u32,
    }
    let mut sws_ctx: Option<Scaler> = None;
    let ui_tx = spawn_ui_encoder(on_frame);
    // Set when the loop ends for a reason other than the user pressing Stop.
    let mut final_reason: Option<String> = None;

    'reconnect: while SENDER_RUNNING.load(Ordering::Relaxed) {
        // The phone starts the RTSP listener asynchronously after an activity
        // lease arrives. After a full camera release, it can take longer than
        // a few quick connection attempts to reopen, so keep trying until the
        // user no longer wants the feed.
        let (mut ictx, video_stream_index, mut decoder, active_hwaccel) = loop {
            if !SENDER_RUNNING.load(Ordering::Acquire) {
                break 'reconnect;
            }
            match open_rtsp_stream(&url, &mut use_hw) {
                Ok(stream) => break stream,
                Err(error) => {
                    if error.fatal {
                        println!("sender: the phone stream cannot be used: {}", error.message);
                        final_reason = Some(error.message);
                        break 'reconnect;
                    }
                    println!("sender: RTSP open failed; retrying: {}", error.message);
                    set_sender_end_reason(format!("RTSP connect pending: {}", error.message));
                    // Check the stop flag in short intervals so user-initiated
                    // shutdown stays responsive while retrying.
                    for _ in 0..10 {
                        if !SENDER_RUNNING.load(Ordering::Acquire) {
                            break 'reconnect;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        };
        DECODER_MODE.store(
            if use_hw { DECODER_HARDWARE } else { DECODER_SOFTWARE },
            Ordering::Release,
        );

        println!(
            "sender: RTSP decode running ({})",
            active_hwaccel.map(hwaccel_name).unwrap_or("software")
        );

        for (stream, packet) in ictx.packets() {
            if !SENDER_RUNNING.load(Ordering::Relaxed) {
                break 'reconnect;
            }
            if stream.index() != video_stream_index {
                continue;
            }
            CLIENT_BYTES_RECEIVED.fetch_add(packet.size() as u64, Ordering::Relaxed);

            if let Err(error) = decoder.send_packet(&packet) {
                if use_hw {
                    println!(
                        "sender: {} rejected a video packet ({error}); falling back to software",
                        active_hwaccel.map(hwaccel_name).unwrap_or("hardware")
                    );
                    HW_DECODE_FAILED_THIS_SESSION.store(true, Ordering::Relaxed);
                    use_hw = false;
                    DECODER_MODE.store(DECODER_SOFTWARE, Ordering::Release);
                    sws_ctx = None;
                    continue 'reconnect;
                } else {
                    println!("sender: software decode failed too — not a hw issue, giving up");
                    final_reason = Some(format!("video decode failed: {error}"));
                    break 'reconnect;
                }
            }

            let mut decoded_frame = ff::util::frame::Video::empty();
            while decoder.receive_frame(&mut decoded_frame).is_ok() {
                CLIENT_FRAMES.fetch_add(1, Ordering::Relaxed);
                let mut sw_frame = ff::util::frame::Video::empty();
                let source_frame: &ff::util::frame::Video = if use_hw {
                    let transfer_result = unsafe {
                        ffi::av_hwframe_transfer_data(
                            sw_frame.as_mut_ptr(),
                            decoded_frame.as_ptr(),
                            0,
                        )
                    };
                    if transfer_result < 0 {
                        println!(
                            "sender: {} frame transfer failed (FFmpeg error {transfer_result}) — falling back to software",
                            active_hwaccel.map(hwaccel_name).unwrap_or("hardware"),
                        );
                        HW_DECODE_FAILED_THIS_SESSION.store(true, Ordering::Relaxed);
                        use_hw = false;
                        DECODER_MODE.store(DECODER_SOFTWARE, Ordering::Release);
                        sws_ctx = None;
                        continue 'reconnect;
                    }
                    &sw_frame
                } else {
                    &decoded_frame
                };

                let (width, height) = (source_frame.width(), source_frame.height());

                let needs_scaler = match &sws_ctx {
                    Some(scaler) => {
                        scaler.format != source_frame.format()
                            || scaler.width != width
                            || scaler.height != height
                    }
                    None => true,
                };

                if needs_scaler {
                    match ff::software::scaling::Context::get(
                        source_frame.format(),
                        width,
                        height,
                        ff::format::Pixel::BGR24,
                        width,
                        height,
                        ff::software::scaling::Flags::BILINEAR,
                    ) {
                        Ok(context) => {
                            if sws_ctx.is_some() {
                                println!(
                                    "sender: frame size changed to {width}x{height}; rebuilding the converter"
                                );
                            }
                            sws_ctx = Some(Scaler {
                                context,
                                format: source_frame.format(),
                                width,
                                height,
                            });
                        }
                        Err(error) => {
                            println!("sender: could not set up frame conversion: {error}");
                            final_reason =
                                Some(format!("could not set up frame conversion: {error}"));
                            break 'reconnect;
                        }
                    }
                }

                let mut bgr_frame = ff::util::frame::Video::empty();
                if let Err(error) = sws_ctx
                    .as_mut()
                    .unwrap()
                    .context
                    .run(source_frame, &mut bgr_frame)
                {
                    println!("sender: frame conversion failed: {error}");
                    final_reason = Some(format!("frame conversion failed: {error}"));
                    break 'reconnect;
                }

                let bgr_bytes = bgr_frame.data(0).to_vec();

                if is_cam_running() && is_cam_active() && cam_client_connected() {
                    push_frame(IncomingFrame::RawBgr(bgr_bytes.clone()));
                }

                if PREVIEW_ENABLED.load(Ordering::Acquire) {
                    let _ = ui_tx.try_send(UiFrame {
                        bgr_data: bgr_bytes,
                        width,
                        height,
                    });
                }
            }
        }
        if SENDER_RUNNING.load(Ordering::Acquire) {
            set_sender_end_reason("RTSP stream ended; reconnecting");
            thread::sleep(Duration::from_millis(250));
        }
    }

    match final_reason {
        Some(reason) => set_sender_end_reason(reason),
        None if SENDER_RUNNING.load(Ordering::Acquire) => {
            set_sender_end_reason("RTSP stream ended unexpectedly")
        }
        None => set_sender_end_reason("stop requested by client"),
    }
    SENDER_RUNNING.store(false, Ordering::Relaxed);
    DECODER_MODE.store(DECODER_NONE, Ordering::Release);
}
