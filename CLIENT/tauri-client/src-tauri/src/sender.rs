// sender.rs — middleman between the phone stream and vc.rs / UI preview.

use crate::audio::{self, AudioPlayer};
use crate::mjpeg::{self, MjpegEnd};
use crate::vc::{
    cam_client_connected, is_cam_active, is_cam_running, push_frame, reset_vc_latency_stats,
    set_condvar_wakeup, vc_dropped_overwrites, vc_handoff_ms, IncomingFrame,
};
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

// Low-latency mode & transport settings (default: Low Latency ON, Auto transport)
static LOW_LATENCY_MODE: AtomicBool = AtomicBool::new(true);
/// 0 = auto (UDP on Wi-Fi in low-latency mode with TCP fallback; TCP on USB/127.0.0.1),
/// 1 = tcp, 2 = udp.
static RTSP_TRANSPORT_PREF: AtomicU8 = AtomicU8::new(0);

// Live per-stage latency telemetry (updated on every decoded video frame)
static LAT_RTSP_OPEN_MS_BITS: AtomicU32 = AtomicU32::new(0);
static LAT_FIRST_FRAME_MS_BITS: AtomicU32 = AtomicU32::new(0);
static LAT_DECODE_MS_BITS: AtomicU32 = AtomicU32::new(0);
static LAT_CONVERT_MS_BITS: AtomicU32 = AtomicU32::new(0);
static LAT_INTER_FRAME_MS_BITS: AtomicU32 = AtomicU32::new(0);
static LAT_JITTER_MS_BITS: AtomicU32 = AtomicU32::new(0);
static LAT_DROPPED_FRAMES: AtomicU64 = AtomicU64::new(0);
static LAT_ACTIVE_TRANSPORT: Mutex<String> = Mutex::new(String::new());

#[derive(Serialize, Clone)]
pub struct LatencyStats {
    pub low_latency_mode: bool,
    pub transport: String,
    pub rtsp_open_ms: f32,
    pub first_frame_ms: f32,
    pub decode_ms: f32,
    pub convert_ms: f32,
    pub vc_handoff_ms: f32,
    pub pipeline_ms: f32,
    pub inter_frame_ms: f32,
    pub jitter_ms: f32,
    pub dropped_frames: u64,
}

#[tauri::command]
pub fn set_low_latency_mode(enabled: bool) {
    LOW_LATENCY_MODE.store(enabled, Ordering::Release);
    set_condvar_wakeup(enabled);
}

#[tauri::command]
pub fn set_rtsp_transport(mode: String) {
    let code = match mode.to_ascii_lowercase().as_str() {
        "tcp" => 1,
        "udp" => 2,
        _ => 0, // auto
    };
    RTSP_TRANSPORT_PREF.store(code, Ordering::Release);
}

#[tauri::command]
pub fn sender_latency_stats() -> LatencyStats {
    let decode_ms = f32::from_bits(LAT_DECODE_MS_BITS.load(Ordering::Relaxed));
    let convert_ms = f32::from_bits(LAT_CONVERT_MS_BITS.load(Ordering::Relaxed));
    let handoff_ms = vc_handoff_ms();
    LatencyStats {
        low_latency_mode: LOW_LATENCY_MODE.load(Ordering::Acquire),
        transport: LAT_ACTIVE_TRANSPORT.lock().unwrap().clone(),
        rtsp_open_ms: f32::from_bits(LAT_RTSP_OPEN_MS_BITS.load(Ordering::Relaxed)),
        first_frame_ms: f32::from_bits(LAT_FIRST_FRAME_MS_BITS.load(Ordering::Relaxed)),
        decode_ms,
        convert_ms,
        vc_handoff_ms: handoff_ms,
        pipeline_ms: decode_ms + convert_ms + handoff_ms,
        inter_frame_ms: f32::from_bits(LAT_INTER_FRAME_MS_BITS.load(Ordering::Relaxed)),
        jitter_ms: f32::from_bits(LAT_JITTER_MS_BITS.load(Ordering::Relaxed)),
        dropped_frames: LAT_DROPPED_FRAMES.load(Ordering::Relaxed) + vc_dropped_overwrites(),
    }
}

fn reset_latency_stats() {
    LAT_RTSP_OPEN_MS_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
    LAT_FIRST_FRAME_MS_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
    LAT_DECODE_MS_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
    LAT_CONVERT_MS_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
    LAT_INTER_FRAME_MS_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
    LAT_JITTER_MS_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
    LAT_DROPPED_FRAMES.store(0, Ordering::Relaxed);
    *LAT_ACTIVE_TRANSPORT.lock().unwrap() = String::new();
    reset_vc_latency_stats();
}

fn ema_store(slot: &AtomicU32, sample: f32) {
    let prev = f32::from_bits(slot.load(Ordering::Relaxed));
    let next = if prev == 0.0 {
        sample
    } else {
        prev * 0.85 + sample * 0.15
    };
    slot.store(next.to_bits(), Ordering::Relaxed);
}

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

#[cfg(target_os = "linux")]
fn client_temperature_c() -> Option<f32> {
    let zones = std::fs::read_dir("/sys/class/thermal").ok()?;
    zones.filter_map(Result::ok).filter(|entry| entry.file_name().to_string_lossy().starts_with("thermal_zone"))
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("temp")).ok())
        .filter_map(|raw| raw.trim().parse::<f32>().ok())
        .map(|value| if value.abs() > 1000.0 { value / 1000.0 } else { value })
        .find(|value| (0.0..=150.0).contains(value))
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

            let mut rgb_bytes = frame.bgr_data;
            for chunk in rgb_bytes.chunks_exact_mut(3) {
                chunk.swap(0, 2);
            }

            if let Some(img_buffer) = RgbImage::from_raw(frame.width, frame.height, rgb_bytes) {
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

    let handle = thread::spawn(move || match source {
        StreamSource::Mjpeg => run_mjpeg(on_frame, url),
        StreamSource::Rtsp => run_rtsp(on_frame, url),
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
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA => "NVIDIA NVDEC/CUDA",
        ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA => "D3D11VA",
        _ => "hardware",
    }
}

unsafe fn try_attach_hw(
    decoder: &mut ff::decoder::Video,
    decoder_codec: &ff::Codec,
    hwaccel_type: ffi::AVHWDeviceType,
) -> Result<(), String> {
    unsafe {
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
        let ctx_ptr = decoder.as_mut_ptr();
        (*ctx_ptr).hw_device_ctx = hw_device_ref;
        (*ctx_ptr).get_format = Some(get_hw_format);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct RtspLatencyOptions {
    transport: &'static str,
    ffmpeg_low_latency: bool,
    decoder_low_latency: bool,
    drop_late_frames: bool,
}

impl RtspLatencyOptions {
    fn from_globals(url: &str) -> Self {
        let low_lat = LOW_LATENCY_MODE.load(Ordering::Acquire);
        let is_loopback = url.contains("127.0.0.1") || url.contains("localhost");
        let pref = RTSP_TRANSPORT_PREF.load(Ordering::Acquire);
        let transport = if is_loopback {
            // adb forward only supports TCP
            "tcp"
        } else {
            match pref {
                1 => "tcp",
                2 => "udp",
                _ => if low_lat { "udp" } else { "tcp" },
            }
        };
        Self {
            transport,
            ffmpeg_low_latency: low_lat,
            decoder_low_latency: low_lat,
            drop_late_frames: low_lat,
        }
    }
}

struct OpenedRtsp {
    ictx: ff::format::context::Input,
    video_stream_index: usize,
    video_time_base: ff::Rational,
    decoder: ff::decoder::Video,
    active_hwaccel: Option<ffi::AVHWDeviceType>,
    audio_stream_index: Option<usize>,
    audio_time_base: Option<ff::Rational>,
    audio_decoder: Option<ff::decoder::Audio>,
    transport: &'static str,
    open_ms: f32,
}

fn pts_to_seconds(pts: Option<i64>, tb: ff::Rational) -> Option<f64> {
    let p = pts?;
    if p == ffi::AV_NOPTS_VALUE || tb.denominator() == 0 {
        return None;
    }
    Some(p as f64 * tb.numerator() as f64 / tb.denominator() as f64)
}

fn open_rtsp_stream(
    url: &str,
    use_hw: &mut bool,
    lat_opts: RtspLatencyOptions,
) -> Result<OpenedRtsp, ff::Error> {
    let open_start = Instant::now();
    let mut opts = ff::Dictionary::new();

    opts.set("rtsp_transport", lat_opts.transport);

    // 2-second socket timeout (in microseconds) so FFmpeg breaks out on drop
    opts.set("stimeout", "2000000");

    if lat_opts.ffmpeg_low_latency {
        // Minimize FFmpeg demuxer buffering & stream analysis startup delay
        opts.set("fflags", "nobuffer+discardcorrupt");
        opts.set("flags", "low_delay");
        opts.set("probesize", "32768");
        opts.set("analyzeduration", "100000"); // 100 ms: fast startup while still detecting AAC track
        opts.set("max_delay", "0");
        if lat_opts.transport == "tcp" {
            opts.set("reorder_queue_size", "0");
        } else {
            opts.set("reorder_queue_size", "8");
        }
    }

    let ictx = ff::format::input_with_dictionary(url, opts)?;

    let video_stream = ictx
        .streams()
        .best(ff::media::Type::Video)
        .expect("no video stream in RTSP source");
    let video_stream_index = video_stream.index();
    let video_time_base = video_stream.time_base();
    let codec_params = video_stream.parameters();

    let decoder_codec = ff::decoder::find(codec_params.id()).expect("no H.264 decoder available");

    let mut context = ff::codec::context::Context::from_parameters(codec_params)?;
    if lat_opts.decoder_low_latency {
        unsafe {
            let ctx_ptr = context.as_mut_ptr();
            // Emit decoded frames immediately without multi-frame reordering/threading queues.
            (*ctx_ptr).flags |= ffi::AV_CODEC_FLAG_LOW_DELAY as i32;
            (*ctx_ptr).flags2 |= ffi::AV_CODEC_FLAG2_FAST as i32;
            // Frame-level threading (FF_THREAD_FRAME) queues 2-4 frames (66-133 ms).
            // Restrict to slice-level threading for zero frame-queue delay.
            (*ctx_ptr).thread_type = ffi::FF_THREAD_SLICE as i32;
        }
    }
    let mut decoder = context.decoder().video()?;

    let mut active_hwaccel = None;
    if *use_hw {
        // Prefer NVIDIA's dedicated decoder where FFmpeg was built with nvcodec.
        // Keep D3D11VA as a fallback for other GPUs and builds without NVDEC.
        for hwaccel_type in [
            ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
            ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
        ] {
            match unsafe { try_attach_hw(&mut decoder, &decoder_codec, hwaccel_type) } {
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

    // Optional AAC audio track — failure to open audio never blocks video.
    let mut audio_stream_index = None;
    let mut audio_time_base = None;
    let mut audio_decoder = None;
    if let Some(audio_stream) = ictx.streams().best(ff::media::Type::Audio) {
        let a_idx = audio_stream.index();
        let a_tb = audio_stream.time_base();
        match ff::codec::context::Context::from_parameters(audio_stream.parameters())
            .and_then(|c| c.decoder().audio())
        {
            Ok(adec) => {
                println!(
                    "sender: RTSP audio track found (stream #{a_idx}, {} Hz, {} ch)",
                    adec.rate(),
                    adec.channels()
                );
                audio_stream_index = Some(a_idx);
                audio_time_base = Some(a_tb);
                audio_decoder = Some(adec);
            }
            Err(err) => {
                println!("sender: RTSP audio decoder open failed (continuing video-only): {err}");
            }
        }
    } else {
        println!("sender: RTSP stream has no audio track (video-only)");
    }

    let open_ms = open_start.elapsed().as_secs_f32() * 1000.0;
    Ok(OpenedRtsp {
        ictx,
        video_stream_index,
        video_time_base,
        decoder,
        active_hwaccel,
        audio_stream_index,
        audio_time_base,
        audio_decoder,
        transport: lat_opts.transport,
        open_ms,
    })
}

fn run_rtsp(on_frame: Channel<InvokeResponseBody>, url: String) {
    ff::init().expect("ffmpeg init failed");
    reset_latency_stats();
    set_condvar_wakeup(LOW_LATENCY_MODE.load(Ordering::Acquire));
    let mut use_hw = HW_DECODE_ENABLED.load(Ordering::Relaxed)
        && !HW_DECODE_FAILED_THIS_SESSION.load(Ordering::Relaxed);

    let mut sws_ctx: Option<ff::software::scaling::Context> = None;
    let ui_tx = spawn_ui_encoder(on_frame);
    let mut udp_failed_once = false;

    'reconnect: while SENDER_RUNNING.load(Ordering::Relaxed) {
        let mut lat_opts = RtspLatencyOptions::from_globals(&url);
        if udp_failed_once && lat_opts.transport == "udp" && RTSP_TRANSPORT_PREF.load(Ordering::Acquire) == 0 {
            lat_opts.transport = "tcp";
        }
        let session_start = Instant::now();

        // The phone starts the RTSP listener asynchronously after an activity
        // lease arrives. After a full camera release, it can take longer than
        // a few quick connection attempts to reopen, so keep trying until the
        // user no longer wants the feed.
        let mut opened = loop {
            if !SENDER_RUNNING.load(Ordering::Acquire) {
                break 'reconnect;
            }
            match open_rtsp_stream(&url, &mut use_hw, lat_opts) {
                Ok(stream) => break stream,
                Err(error) => {
                    println!("sender: RTSP ({}) open failed; retrying: {error}", lat_opts.transport);
                    if lat_opts.transport == "udp" && RTSP_TRANSPORT_PREF.load(Ordering::Acquire) == 0 {
                        println!("sender: auto transport falling back from UDP to TCP");
                        udp_failed_once = true;
                        lat_opts.transport = "tcp";
                    }
                    set_sender_end_reason(format!("RTSP connect pending: {error}"));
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
        LAT_RTSP_OPEN_MS_BITS.store(opened.open_ms.to_bits(), Ordering::Relaxed);
        *LAT_ACTIVE_TRANSPORT.lock().unwrap() = opened.transport.to_string();
        DECODER_MODE.store(
            if use_hw { DECODER_HARDWARE } else { DECODER_SOFTWARE },
            Ordering::Release,
        );

        println!(
            "sender: RTSP decode running ({}, {}, open={:.1} ms, low_latency={})",
            opened.active_hwaccel.map(hwaccel_name).unwrap_or("software"),
            opened.transport,
            opened.open_ms,
            lat_opts.ffmpeg_low_latency
        );

        // Audio playback state is scoped to this RTSP connection so any
        // disconnect or reconnect cleanly tears down and resets the WASAPI stream.
        let mut audio_player: Option<AudioPlayer> = None;
        let mut swr_ctx: Option<ff::software::resampling::Context> = None;
        let mut swr_in_spec: Option<(ff::format::Sample, ff::ChannelLayout, u32)> = None;
        let mut pcm_scratch: Vec<f32> = Vec::new();
        let mut latest_video_pts: Option<(f64, Instant)> = None;
        let mut last_audio_open_fail: Option<Instant> = None;
        let mut first_frame_recorded = false;
        let mut last_frame_at: Option<Instant> = None;
        let mut avg_interval_ms: f32 = 33.3;

        for (stream, packet) in opened.ictx.packets() {
            if !SENDER_RUNNING.load(Ordering::Relaxed) {
                break 'reconnect;
            }
            let pkt_stream_index = stream.index();

            // --- Audio packet path ---
            if opened.audio_stream_index == Some(pkt_stream_index) {
                CLIENT_BYTES_RECEIVED.fetch_add(packet.size() as u64, Ordering::Relaxed);

                if !audio::is_audio_enabled() {
                    if audio_player.is_some() {
                        audio_player = None;
                        swr_ctx = None;
                        swr_in_spec = None;
                    }
                    continue;
                }

                // Hot-swap WASAPI device if the user changed selection mid-stream.
                let cur_gen = audio::device_generation();
                if audio_player
                    .as_ref()
                    .is_some_and(|p| p.generation() != cur_gen)
                {
                    audio_player = None;
                    swr_ctx = None;
                    swr_in_spec = None;
                    last_audio_open_fail = None;
                }

                if audio_player.is_none() {
                    let retry_ok = last_audio_open_fail
                        .map_or(true, |at| at.elapsed() >= Duration::from_secs(2));
                    if retry_ok {
                        match AudioPlayer::open() {
                            Ok(player) => {
                                audio_player = Some(player);
                                last_audio_open_fail = None;
                            }
                            Err(err) => {
                                eprintln!("sender: audio output open failed: {err}");
                                last_audio_open_fail = Some(Instant::now());
                            }
                        }
                    }
                }

                if let (Some(adec), Some(player), Some(a_tb)) = (
                    opened.audio_decoder.as_mut(),
                    audio_player.as_mut(),
                    opened.audio_time_base,
                ) {
                    if adec.send_packet(&packet).is_ok() {
                        let mut decoded_audio = ff::util::frame::Audio::empty();
                        while adec.receive_frame(&mut decoded_audio).is_ok() {
                            let in_fmt = decoded_audio.format();
                            let in_rate = decoded_audio.rate();
                            let in_layout = if decoded_audio.channel_layout().is_empty() {
                                ff::ChannelLayout::default(decoded_audio.channels() as i32)
                            } else {
                                decoded_audio.channel_layout()
                            };
                            let spec = (in_fmt, in_layout, in_rate);

                            if swr_ctx.is_none() || swr_in_spec != Some(spec) {
                                let out_layout =
                                    ff::ChannelLayout::default(player.channels() as i32);
                                match ff::software::resampling::Context::get(
                                    in_fmt,
                                    in_layout,
                                    in_rate,
                                    ff::format::Sample::F32(ff::format::sample::Type::Packed),
                                    out_layout,
                                    player.sample_rate(),
                                ) {
                                    Ok(ctx) => {
                                        swr_ctx = Some(ctx);
                                        swr_in_spec = Some(spec);
                                    }
                                    Err(err) => {
                                        eprintln!("sender: failed to build swresample context: {err}");
                                        continue;
                                    }
                                }
                            }

                            let mut resampled = ff::util::frame::Audio::empty();
                            if swr_ctx
                                .as_mut()
                                .unwrap()
                                .run(&decoded_audio, &mut resampled)
                                .is_ok()
                            {
                                let sample_count = resampled.samples() * player.channels();
                                let byte_len = sample_count * std::mem::size_of::<f32>();
                                let raw = resampled.data(0);
                                if raw.len() >= byte_len {
                                    pcm_scratch.clear();
                                    pcm_scratch.reserve(sample_count);
                                    for chunk in raw[..byte_len].chunks_exact(4) {
                                        pcm_scratch.push(f32::from_ne_bytes([
                                            chunk[0], chunk[1], chunk[2], chunk[3],
                                        ]));
                                    }

                                    let audio_pts_sec = pts_to_seconds(
                                        decoded_audio.pts().or_else(|| packet.pts()),
                                        a_tb,
                                    );
                                    let av_delta_ms = match (audio_pts_sec, latest_video_pts) {
                                        (Some(a_sec), Some((v_sec, v_at))) => {
                                            let est_v = v_sec + v_at.elapsed().as_secs_f64();
                                            Some(((a_sec - est_v) * 1000.0) as f32)
                                        }
                                        _ => None,
                                    };
                                    player.push_samples(&pcm_scratch, av_delta_ms);
                                }
                            }
                        }
                    }
                }
                continue;
            }

            // --- Video packet path ---
            if pkt_stream_index != opened.video_stream_index {
                continue;
            }
            CLIENT_BYTES_RECEIVED.fetch_add(packet.size() as u64, Ordering::Relaxed);
            let decode_start = Instant::now();

            if let Err(error) = opened.decoder.send_packet(&packet) {
                if use_hw {
                    println!(
                        "sender: {} rejected a video packet ({error}); falling back to software",
                        opened.active_hwaccel.map(hwaccel_name).unwrap_or("hardware")
                    );
                    HW_DECODE_FAILED_THIS_SESSION.store(true, Ordering::Relaxed);
                    use_hw = false;
                    DECODER_MODE.store(DECODER_SOFTWARE, Ordering::Release);
                    sws_ctx = None;
                    continue 'reconnect;
                } else {
                    println!("sender: software decode failed too — not a hw issue, giving up");
                    break 'reconnect;
                }
            }

            let mut decoded_frame = ff::util::frame::Video::empty();
            let mut got_frame = false;
            if lat_opts.drop_late_frames {
                // Drain decoder queue and keep only the newest decoded frame so
                // bursts never build up a multi-frame backlog.
                let mut newer = ff::util::frame::Video::empty();
                while opened.decoder.receive_frame(&mut newer).is_ok() {
                    if got_frame {
                        LAT_DROPPED_FRAMES.fetch_add(1, Ordering::Relaxed);
                    }
                    std::mem::swap(&mut decoded_frame, &mut newer);
                    got_frame = true;
                }
            }

            let mut process_frame = |decoded_frame: &ff::util::frame::Video| -> Result<(), ()> {
                let decode_ms = decode_start.elapsed().as_secs_f32() * 1000.0;
                ema_store(&LAT_DECODE_MS_BITS, decode_ms);

                CLIENT_FRAMES.fetch_add(1, Ordering::Relaxed);
                let now = Instant::now();
                if !first_frame_recorded {
                    first_frame_recorded = true;
                    let ff_ms = session_start.elapsed().as_secs_f32() * 1000.0;
                    LAT_FIRST_FRAME_MS_BITS.store(ff_ms.to_bits(), Ordering::Relaxed);
                }
                if let Some(prev) = last_frame_at {
                    let dt = now.duration_since(prev).as_secs_f32() * 1000.0;
                    avg_interval_ms = avg_interval_ms * 0.9 + dt * 0.1;
                    let jitter = (dt - avg_interval_ms).abs();
                    ema_store(&LAT_INTER_FRAME_MS_BITS, avg_interval_ms);
                    ema_store(&LAT_JITTER_MS_BITS, jitter);
                }
                last_frame_at = Some(now);

                if let Some(v_sec) = pts_to_seconds(
                    decoded_frame.pts().or_else(|| packet.pts()),
                    opened.video_time_base,
                ) {
                    latest_video_pts = Some((v_sec, now));
                }

                let convert_start = Instant::now();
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
                            opened.active_hwaccel.map(hwaccel_name).unwrap_or("hardware"),
                        );
                        HW_DECODE_FAILED_THIS_SESSION.store(true, Ordering::Relaxed);
                        return Err(());
                    }
                    &sw_frame
                } else {
                    decoded_frame
                };

                let (width, height) = (source_frame.width(), source_frame.height());

                if sws_ctx.is_none() {
                    sws_ctx = Some(
                        ff::software::scaling::Context::get(
                            source_frame.format(),
                            width,
                            height,
                            ff::format::Pixel::BGR24,
                            width,
                            height,
                            ff::software::scaling::Flags::BILINEAR,
                        )
                        .expect("failed to build sws scaling context"),
                    );
                }

                let mut bgr_frame = ff::util::frame::Video::empty();
                sws_ctx
                    .as_mut()
                    .unwrap()
                    .run(source_frame, &mut bgr_frame)
                    .expect("sws_scale failed");

                let bgr_bytes = bgr_frame.data(0).to_vec();
                let convert_ms = convert_start.elapsed().as_secs_f32() * 1000.0;
                ema_store(&LAT_CONVERT_MS_BITS, convert_ms);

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
                Ok(())
            };

            if lat_opts.drop_late_frames {
                if got_frame && process_frame(&decoded_frame).is_err() {
                    use_hw = false;
                    DECODER_MODE.store(DECODER_SOFTWARE, Ordering::Release);
                    sws_ctx = None;
                    continue 'reconnect;
                }
            } else {
                while opened.decoder.receive_frame(&mut decoded_frame).is_ok() {
                    if process_frame(&decoded_frame).is_err() {
                        use_hw = false;
                        DECODER_MODE.store(DECODER_SOFTWARE, Ordering::Release);
                        sws_ctx = None;
                        continue 'reconnect;
                    }
                }
            }
        }
        drop(audio_player);
        if SENDER_RUNNING.load(Ordering::Acquire) {
            set_sender_end_reason("RTSP stream ended; reconnecting");
            thread::sleep(Duration::from_millis(250));
        }
    }

    audio::clear_stats();
    if SENDER_RUNNING.load(Ordering::Acquire) {
        set_sender_end_reason("RTSP stream ended unexpectedly");
    } else {
        set_sender_end_reason("stop requested by client");
    }
    SENDER_RUNNING.store(false, Ordering::Relaxed);
    DECODER_MODE.store(DECODER_NONE, Ordering::Release);
}

#[cfg(test)]
mod latency_bench {
    use super::*;

    fn run_one_bench(label: &str, url: &str, opts: RtspLatencyOptions, secs: u64) {
        ff::init().unwrap();
        let mut use_hw = true;
        let t0 = Instant::now();
        let mut opened = match open_rtsp_stream(url, &mut use_hw, opts) {
            Ok(o) => o,
            Err(e) => {
                println!("[{label}] open failed: {e}");
                return;
            }
        };
        let mut sws_ctx: Option<ff::software::scaling::Context> = None;
        let mut frames = 0u64;
        let mut dropped = 0u64;
        let mut first_frame_ms = None;
        let mut sum_decode_ms = 0.0f64;
        let mut sum_convert_ms = 0.0f64;
        let mut last_at: Option<Instant> = None;
        let mut intervals: Vec<f32> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(secs);

        for (stream, packet) in opened.ictx.packets() {
            if Instant::now() >= deadline {
                break;
            }
            if stream.index() != opened.video_stream_index {
                continue;
            }
            let dec_start = Instant::now();
            if opened.decoder.send_packet(&packet).is_err() {
                continue;
            }
            let mut df = ff::util::frame::Video::empty();
            let mut got = false;
            if opts.drop_late_frames {
                let mut newer = ff::util::frame::Video::empty();
                while opened.decoder.receive_frame(&mut newer).is_ok() {
                    if got {
                        dropped += 1;
                    }
                    std::mem::swap(&mut df, &mut newer);
                    got = true;
                }
            } else {
                got = opened.decoder.receive_frame(&mut df).is_ok();
            }
            if !got {
                continue;
            }
            sum_decode_ms += dec_start.elapsed().as_secs_f64() * 1000.0;
            let now = Instant::now();
            if first_frame_ms.is_none() {
                first_frame_ms = Some(t0.elapsed().as_secs_f32() * 1000.0);
            }
            if let Some(prev) = last_at {
                intervals.push(now.duration_since(prev).as_secs_f32() * 1000.0);
            }
            last_at = Some(now);

            let conv_start = Instant::now();
            let mut sw_frame = ff::util::frame::Video::empty();
            let src: &ff::util::frame::Video = if use_hw {
                let r = unsafe { ffi::av_hwframe_transfer_data(sw_frame.as_mut_ptr(), df.as_ptr(), 0) };
                if r < 0 { continue; }
                &sw_frame
            } else {
                &df
            };
            let (w, h) = (src.width(), src.height());
            if sws_ctx.is_none() {
                sws_ctx = ff::software::scaling::Context::get(
                    src.format(), w, h, ff::format::Pixel::BGR24, w, h,
                    ff::software::scaling::Flags::BILINEAR,
                ).ok();
            }
            let mut bgr = ff::util::frame::Video::empty();
            if let Some(sws) = sws_ctx.as_mut() {
                let _ = sws.run(src, &mut bgr);
            }
            sum_convert_ms += conv_start.elapsed().as_secs_f64() * 1000.0;
            frames += 1;
        }
        intervals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p95 = intervals.get((intervals.len() * 95) / 100).copied().unwrap_or(0.0);
        let avg_dec = if frames > 0 { sum_decode_ms / frames as f64 } else { 0.0 };
        let avg_conv = if frames > 0 { sum_convert_ms / frames as f64 } else { 0.0 };
        println!(
            "[{label}] hw={} open={:.1}ms first_frame={:.1}ms frames={} avg_decode={:.2}ms avg_convert={:.2}ms p95_dt={:.1}ms dropped={}",
            opened.active_hwaccel.map(hwaccel_name).unwrap_or("sw"),
            opened.open_ms,
            first_frame_ms.unwrap_or(-1.0),
            frames,
            avg_dec,
            avg_conv,
            p95,
            dropped,
        );
    }

    #[test]
    #[ignore]
    fn bench_rtsp_latency_steps() {
        let usb_url = std::env::var("AWC_BENCH_URL").unwrap_or_else(|_| "rtsp://127.0.0.1:8554/awa".into());
        run_one_bench(
            "0_baseline_tcp",
            &usb_url,
            RtspLatencyOptions { transport: "tcp", ffmpeg_low_latency: false, decoder_low_latency: false, drop_late_frames: false },
            5,
        );
        run_one_bench(
            "1_ffmpeg_lowlat_tcp",
            &usb_url,
            RtspLatencyOptions { transport: "tcp", ffmpeg_low_latency: true, decoder_low_latency: false, drop_late_frames: false },
            5,
        );
        run_one_bench(
            "2_decoder_lowlat_drop_tcp",
            &usb_url,
            RtspLatencyOptions { transport: "tcp", ffmpeg_low_latency: true, decoder_low_latency: true, drop_late_frames: true },
            5,
        );
        if let Ok(wifi_url) = std::env::var("AWC_BENCH_WIFI_URL") {
            run_one_bench(
                "3_wifi_tcp_lowlat",
                &wifi_url,
                RtspLatencyOptions { transport: "tcp", ffmpeg_low_latency: true, decoder_low_latency: true, drop_late_frames: true },
                5,
            );
            run_one_bench(
                "4_wifi_udp_lowlat",
                &wifi_url,
                RtspLatencyOptions { transport: "udp", ffmpeg_low_latency: true, decoder_low_latency: true, drop_late_frames: true },
                5,
            );
        }
    }
}
