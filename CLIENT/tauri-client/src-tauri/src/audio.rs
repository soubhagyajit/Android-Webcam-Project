// audio.rs — WASAPI audio output (via cpal) with a low-latency ring buffer,
// RTP/PTS-based A/V sync offset, and adaptive drift correction.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Target steady-state audio buffer depth (20–60 ms window; 55 ms nominal so at
/// least two 21.3 ms AAC frames + Wi-Fi/WASAPI jitter are always buffered).
const TARGET_BUFFER_MS: f32 = 55.0;
/// Never shrink below 40 ms (~2 AAC frames) so A/V sync adjustments cannot starve
/// the WASAPI callback between consecutive 21.3 ms AAC packets.
const MIN_BUFFER_MS: f32 = 40.0;
const MAX_BUFFER_MS: f32 = 600.0;
/// Ring buffer capacity in milliseconds (headroom for up to +500 ms sync offset).
const RING_CAPACITY_MS: usize = 1000;

static AUDIO_ENABLED: AtomicBool = AtomicBool::new(false);
static AUDIO_MUTED: AtomicBool = AtomicBool::new(false);
static AUDIO_VOLUME_BITS: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static AUDIO_DELAY_MS: AtomicI32 = AtomicI32::new(0);
static SELECTED_DEVICE_NAME: Mutex<Option<String>> = Mutex::new(None);
/// Incremented whenever output device or enabled state changes so sender.rs
/// can rebuild the WASAPI stream cleanly mid-session.
static DEVICE_GENERATION: AtomicU64 = AtomicU64::new(0);

// Live telemetry read by the UI and diagnostics
static STATS_ACTIVE: AtomicBool = AtomicBool::new(false);
static STATS_DEVICE_NAME: Mutex<String> = Mutex::new(String::new());
static STATS_SAMPLE_RATE: AtomicU32 = AtomicU32::new(0);
static STATS_CHANNELS: AtomicU32 = AtomicU32::new(0);
static STATS_BUFFER_MS_BITS: AtomicU32 = AtomicU32::new(0);
static STATS_TARGET_MS_BITS: AtomicU32 = AtomicU32::new(0);
static STATS_AV_SYNC_MS_BITS: AtomicU32 = AtomicU32::new(f32::NAN.to_bits());
static STATS_DRIFT_PPM_BITS: AtomicU32 = AtomicU32::new(0);
static STATS_UNDERRUNS: AtomicU64 = AtomicU64::new(0);
static STATS_OVERRUNS: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Serialize, Clone)]
pub struct AudioStats {
    pub active: bool,
    pub enabled: bool,
    pub muted: bool,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub buffer_ms: f32,
    pub target_ms: f32,
    pub av_sync_ms: Option<f32>,
    pub drift_ppm: f32,
    pub underruns: u64,
    pub overruns: u64,
}

#[tauri::command]
pub fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.name().ok());

    let mut out = Vec::new();
    if let Ok(devices) = host.output_devices() {
        for dev in devices {
            if let Ok(name) = dev.name() {
                let is_default = default_name.as_deref() == Some(name.as_str());
                out.push(AudioDeviceInfo { name, is_default });
            }
        }
    }
    // Put default first, then alphabetical for stable dropdown ordering.
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.cmp(&b.name)));
    out
}

#[tauri::command]
pub fn set_audio_enabled(enabled: bool) {
    let prev = AUDIO_ENABLED.swap(enabled, Ordering::AcqRel);
    if prev != enabled {
        DEVICE_GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

#[tauri::command]
pub fn set_audio_device(device_name: Option<String>) {
    let normalized = device_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut guard = SELECTED_DEVICE_NAME.lock().unwrap();
    if *guard != normalized {
        *guard = normalized;
        DEVICE_GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

#[tauri::command]
pub fn set_audio_volume(volume: f32) {
    let clamped = if volume.is_finite() {
        volume.clamp(0.0, 2.0)
    } else {
        1.0
    };
    AUDIO_VOLUME_BITS.store(clamped.to_bits(), Ordering::Release);
}

#[tauri::command]
pub fn set_audio_muted(muted: bool) {
    AUDIO_MUTED.store(muted, Ordering::Release);
}

#[tauri::command]
pub fn set_audio_delay_ms(delay_ms: i32) {
    AUDIO_DELAY_MS.store(delay_ms.clamp(-500, 500), Ordering::Release);
}

#[tauri::command]
pub fn audio_stats() -> AudioStats {
    let av_sync = f32::from_bits(STATS_AV_SYNC_MS_BITS.load(Ordering::Acquire));
    AudioStats {
        active: STATS_ACTIVE.load(Ordering::Acquire),
        enabled: AUDIO_ENABLED.load(Ordering::Acquire),
        muted: AUDIO_MUTED.load(Ordering::Acquire),
        device_name: STATS_DEVICE_NAME.lock().unwrap().clone(),
        sample_rate: STATS_SAMPLE_RATE.load(Ordering::Acquire),
        channels: STATS_CHANNELS.load(Ordering::Acquire) as u16,
        buffer_ms: f32::from_bits(STATS_BUFFER_MS_BITS.load(Ordering::Acquire)),
        target_ms: f32::from_bits(STATS_TARGET_MS_BITS.load(Ordering::Acquire)),
        av_sync_ms: av_sync.is_finite().then_some(av_sync),
        drift_ppm: f32::from_bits(STATS_DRIFT_PPM_BITS.load(Ordering::Acquire)),
        underruns: STATS_UNDERRUNS.load(Ordering::Acquire),
        overruns: STATS_OVERRUNS.load(Ordering::Acquire),
    }
}

pub fn is_audio_enabled() -> bool {
    AUDIO_ENABLED.load(Ordering::Acquire)
}

pub fn device_generation() -> u64 {
    DEVICE_GENERATION.load(Ordering::Acquire)
}

pub fn clear_stats() {
    STATS_ACTIVE.store(false, Ordering::Release);
    STATS_BUFFER_MS_BITS.store(0.0_f32.to_bits(), Ordering::Release);
    STATS_TARGET_MS_BITS.store(0.0_f32.to_bits(), Ordering::Release);
    STATS_AV_SYNC_MS_BITS.store(f32::NAN.to_bits(), Ordering::Release);
    STATS_DRIFT_PPM_BITS.store(0.0_f32.to_bits(), Ordering::Release);
}

/// Shared atomic parameters read by the real-time WASAPI callback (lock-free).
struct CallbackState {
    /// Desired buffer fill in frames (updated by producer from delay_ms + A/V sync).
    target_frames: AtomicU32,
}

/// Active WASAPI playback session backed by a lock-free SPSC ring buffer.
pub struct AudioPlayer {
    _stream: cpal::Stream,
    producer: ringbuf::HeapProd<f32>,
    sample_rate: u32,
    channels: usize,
    device_name: String,
    generation: u64,
    cb_state: Arc<CallbackState>,
    /// Smoothed A/V PTS delta (audio_pts - video_pts) in ms.
    smoothed_av_delta_ms: Option<f32>,
}

impl AudioPlayer {
    /// Opens the currently selected WASAPI output device (or system default)
    /// and starts a low-latency playback stream.
    pub fn open() -> Result<Self, String> {
        let generation = device_generation();
        let host = cpal::default_host();
        let wanted_name = SELECTED_DEVICE_NAME.lock().unwrap().clone();

        let device = if let Some(ref wanted) = wanted_name {
            host.output_devices()
                .map_err(|e| format!("failed to enumerate audio devices: {e}"))?
                .find(|d| d.name().ok().as_deref() == Some(wanted.as_str()))
                .or_else(|| {
                    println!(
                        "audio: requested device '{wanted}' not found; falling back to default"
                    );
                    host.default_output_device()
                })
        } else {
            host.default_output_device()
        }
        .ok_or_else(|| "no audio output device available".to_string())?;

        let device_name = device.name().unwrap_or_else(|_| "Default Output".to_string());
        let supported = device
            .default_output_config()
            .map_err(|e| format!("failed to get default output config for '{device_name}': {e}"))?;

        let sample_rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();

        let capacity_samples = (sample_rate as usize * RING_CAPACITY_MS / 1000) * channels;
        let rb = HeapRb::<f32>::new(capacity_samples.max(channels * 4096));
        let (producer, mut consumer) = rb.split();

        let initial_target_frames = compute_target_frames(sample_rate, 0.0);
        let cb_state = Arc::new(CallbackState {
            target_frames: AtomicU32::new(initial_target_frames),
        });
        let cb_state_clone = Arc::clone(&cb_state);

        // Adaptive resampler state owned exclusively by the audio callback thread.
        let mut smoothed_fill_frames = initial_target_frames as f32;
        let mut frac_pos: f64 = 0.0;
        let mut prev_frame = vec![0.0_f32; channels];
        let mut curr_frame = vec![0.0_f32; channels];
        // Pre-buffer until we reach target_frames on startup and after any underrun,
        // preventing the callback from oscillating between 0 ms and 1 packet (stuttering).
        let mut buffering = true;
        let mut muted_ramp: f32 = 0.0;

        // Core f32 rendering closure shared across f32/i16/u16 device sample formats.
        let mut render_f32 = move |out_samples: &mut [f32]| {
            let out_frames = out_samples.len() / channels;
            let avail_frames = consumer.occupied_len() / channels;
            let target_frames = cb_state_clone.target_frames.load(Ordering::Relaxed) as f32;

            let buffer_ms = (avail_frames as f32) * 1000.0 / (sample_rate as f32);
            let target_ms = target_frames * 1000.0 / (sample_rate as f32);
            STATS_BUFFER_MS_BITS.store(buffer_ms.to_bits(), Ordering::Relaxed);
            STATS_TARGET_MS_BITS.store(target_ms.to_bits(), Ordering::Relaxed);

            // Wait until the ring buffer has accumulated target_frames before starting
            // (or resuming after an underrun) so we never stutter packet-by-packet.
            if buffering {
                let min_start = (target_frames as usize).max(out_frames + 2);
                if avail_frames < min_start {
                    out_samples.fill(0.0);
                    muted_ramp = 0.0;
                    STATS_DRIFT_PPM_BITS.store(0.0_f32.to_bits(), Ordering::Relaxed);
                    return;
                }
                for ch in 0..channels {
                    prev_frame[ch] = consumer.try_pop().unwrap_or(0.0);
                }
                for ch in 0..channels {
                    curr_frame[ch] = consumer.try_pop().unwrap_or(0.0);
                }
                frac_pos = 0.0;
                smoothed_fill_frames = avail_frames as f32;
                buffering = false;
            }

            // Exponential moving average of buffer occupancy (~0.5s time constant).
            smoothed_fill_frames = smoothed_fill_frames * 0.985 + (avail_frames as f32) * 0.015;
            let error_frames = smoothed_fill_frames - target_frames;
            let deadband_frames = (sample_rate as f32) * 0.010; // +/- 10 ms deadband

            // Gentle proportional rate adjustment (±0.5% max = ±5000 ppm) so clock
            // drift between phone and PC never accumulates over multi-hour sessions
            // and never causes audible pitch warble or clicks.
            let rate_step: f64 = if error_frames.abs() <= deadband_frames {
                1.0
            } else {
                let adj = (error_frames / (sample_rate as f32 * 0.8)).clamp(-0.005, 0.005);
                1.0 + adj as f64
            };

            let drift_ppm = ((rate_step - 1.0) * 1_000_000.0) as f32;
            STATS_DRIFT_PPM_BITS.store(drift_ppm.to_bits(), Ordering::Relaxed);

            let muted = AUDIO_MUTED.load(Ordering::Relaxed);
            let target_gain = if muted {
                0.0
            } else {
                f32::from_bits(AUDIO_VOLUME_BITS.load(Ordering::Relaxed))
            };

            let mut underran = false;
            for f in 0..out_frames {
                // Smooth gain ramp (~5 ms) avoids clicks on mute/unmute or underrun recovery.
                muted_ramp += (target_gain - muted_ramp) * 0.01;

                while frac_pos >= 1.0 {
                    if consumer.occupied_len() >= channels {
                        prev_frame.copy_from_slice(&curr_frame);
                        for ch in 0..channels {
                            curr_frame[ch] = consumer.try_pop().unwrap_or(0.0);
                        }
                        frac_pos -= 1.0;
                    } else {
                        underran = true;
                        // Decay smoothly toward silence and re-enter pre-buffering.
                        for ch in 0..channels {
                            prev_frame[ch] *= 0.9;
                            curr_frame[ch] = 0.0;
                        }
                        frac_pos = 0.0;
                        break;
                    }
                }

                let t = frac_pos as f32;
                let base = f * channels;
                for ch in 0..channels {
                    let sample = prev_frame[ch] + (curr_frame[ch] - prev_frame[ch]) * t;
                    out_samples[base + ch] = (sample * muted_ramp).clamp(-1.0, 1.0);
                }
                frac_pos += rate_step;
            }

            if underran {
                buffering = true;
                STATS_UNDERRUNS.fetch_add(1, Ordering::Relaxed);
            }
        };

        let err_fn = |err| eprintln!("audio: WASAPI stream error: {err}");

        let stream = match sample_format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _| render_f32(data),
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => {
                let mut scratch = Vec::<f32>::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        scratch.resize(data.len(), 0.0);
                        render_f32(&mut scratch);
                        for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                            *dst = (src * i16::MAX as f32) as i16;
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let mut scratch = Vec::<f32>::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [u16], _| {
                        scratch.resize(data.len(), 0.0);
                        render_f32(&mut scratch);
                        for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                            *dst = ((src * 0.5 + 0.5) * u16::MAX as f32) as u16;
                        }
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                return Err(format!(
                    "unsupported WASAPI sample format {other:?} on '{device_name}'"
                ));
            }
        }
        .map_err(|e| format!("failed to build WASAPI output stream on '{device_name}': {e}"))?;

        stream
            .play()
            .map_err(|e| format!("failed to start WASAPI output stream on '{device_name}': {e}"))?;

        STATS_ACTIVE.store(true, Ordering::Release);
        *STATS_DEVICE_NAME.lock().unwrap() = device_name.clone();
        STATS_SAMPLE_RATE.store(sample_rate, Ordering::Release);
        STATS_CHANNELS.store(channels as u32, Ordering::Release);
        STATS_UNDERRUNS.store(0, Ordering::Release);
        STATS_OVERRUNS.store(0, Ordering::Release);

        println!(
            "audio: WASAPI playback started on '{device_name}' ({sample_rate} Hz, {channels} ch, {sample_format:?})"
        );

        Ok(Self {
            _stream: stream,
            producer,
            sample_rate,
            channels,
            device_name,
            generation,
            cb_state,
            smoothed_av_delta_ms: None,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Pushes interleaved f32 samples (already resampled to `self.sample_rate`
    /// and `self.channels`) into the ring buffer, updating the A/V sync target.
    ///
    /// `av_delta_ms`: `(audio_pts - latest_video_pts) * 1000.0`, if both PTS
    /// values are known. Positive means audio packets are ahead of video.
    pub fn push_samples(&mut self, samples: &[f32], av_delta_ms: Option<f32>) {
        // Update smoothed A/V delta and target buffer depth.
        let sync_adjust_ms = if let Some(delta) = av_delta_ms {
            if delta.is_finite() && delta.abs() < 2000.0 {
                let s = match self.smoothed_av_delta_ms {
                    Some(prev) => prev * 0.9 + delta * 0.1,
                    None => delta,
                };
                self.smoothed_av_delta_ms = Some(s);
                STATS_AV_SYNC_MS_BITS.store(s.to_bits(), Ordering::Relaxed);
                // If audio PTS is ahead of video PTS by +X ms, hold ~X ms more in
                // the audio buffer (bounded) so audio plays out aligned with video.
                s.clamp(-25.0, 120.0)
            } else {
                0.0
            }
        } else {
            0.0
        };

        let target_frames = compute_target_frames(self.sample_rate, sync_adjust_ms);
        self.cb_state
            .target_frames
            .store(target_frames, Ordering::Relaxed);

        // Hard overrun cap: if a network burst pushes buffer > target + 120 ms,
        // drop this incoming chunk instead of letting audio latency grow.
        let occupied_frames = self.producer.occupied_len() / self.channels;
        let hard_cap_frames = target_frames as usize + (self.sample_rate as usize * 120 / 1000);
        if occupied_frames > hard_cap_frames {
            STATS_OVERRUNS.fetch_add(1, Ordering::Relaxed);
            return;
        }

        let written = self.producer.push_slice(samples);
        if written < samples.len() {
            STATS_OVERRUNS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        clear_stats();
        println!("audio: WASAPI playback stopped on '{}'", self.device_name);
    }
}

fn compute_target_frames(sample_rate: u32, av_sync_adjust_ms: f32) -> u32 {
    let delay_ms = AUDIO_DELAY_MS.load(Ordering::Relaxed) as f32;
    let total_ms = (TARGET_BUFFER_MS + delay_ms + av_sync_adjust_ms).clamp(MIN_BUFFER_MS, MAX_BUFFER_MS);
    ((total_ms / 1000.0) * sample_rate as f32).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_audio_devices_enumerates_wasapi() {
        let devices = list_audio_devices();
        println!("WASAPI output devices ({}):", devices.len());
        for d in &devices {
            println!("  - {} (default={})", d.name, d.is_default);
        }
        assert!(!devices.is_empty(), "expected at least one WASAPI output device");
    }

    #[test]
    fn test_target_frames_clamping() {
        set_audio_delay_ms(0);
        assert_eq!(compute_target_frames(48_000, 0.0), 2640); // 55 ms @ 48 kHz
        set_audio_delay_ms(200);
        assert_eq!(compute_target_frames(48_000, 0.0), 12_240); // 255 ms @ 48 kHz
        set_audio_delay_ms(-500);
        assert_eq!(compute_target_frames(48_000, 0.0), 1920); // clamped to MIN_BUFFER_MS (40 ms)
        set_audio_delay_ms(0);
    }
}
