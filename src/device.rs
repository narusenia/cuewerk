//! Device output: plays an `Engine` straight to the OS default output device through cpal (REQ-CORE-006,
//! ADR-0002). Build with the `device` feature.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::engine::Engine;

#[cfg(windows)]
mod exclusive;

/// The default output device and the f32 config cuewerk will open it with.
pub struct Device {
    device: cpal::Device,
    config: cpal::StreamConfig,
    buffers: cpal::SupportedBufferSize,
    exclusive: bool,
    /// Frames asked for, before clamping to the shared-mode range (exclusive mode has its own).
    asked_frames: u32,
}

enum Backend {
    Cpal(#[allow(dead_code)] cpal::Stream),
    #[cfg(windows)]
    Exclusive(#[allow(dead_code)] exclusive::Stream),
}

/// A running output stream; dropping it stops the sound.
pub struct Output {
    _stream: Backend,
    exclusive_error: Option<String>,
    latency: Arc<AtomicU64>,
    frames: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
    realtime_denied: Arc<AtomicBool>,
}

impl Device {
    /// The default output device at its default rate, as 32-bit float.
    pub fn default_output() -> Result<Device, String> {
        let device = cpal::default_host().default_output_device().ok_or("no output device")?;
        let default = device.default_output_config().map_err(|e| e.to_string())?;
        let config = if default.sample_format() == cpal::SampleFormat::F32 {
            default
        } else {
            // Some backends (e.g. ALSA) default to integers; take an f32 config at the same rate.
            device
                .supported_output_configs()
                .map_err(|e| e.to_string())?
                .filter(|c| c.sample_format() == cpal::SampleFormat::F32)
                .find_map(|c| c.try_with_sample_rate(default.sample_rate()))
                .ok_or("the output device has no 32-bit float format")?
        };
        Ok(Device { device, buffers: *config.buffer_size(), config: config.config(), exclusive: false, asked_frames: 0 })
    }

    /// Asks for `frames` per callback (smaller is lower latency, but risks dropouts), clamped to what the device
    /// reports; 0 keeps the OS default. Returns the frames that will be asked for, or 0 for the default.
    pub fn set_buffer_frames(&mut self, frames: u32) -> u32 {
        self.asked_frames = frames;
        let frames = match self.buffers {
            _ if frames == 0 => 0,
            cpal::SupportedBufferSize::Range { min, max } => frames.clamp(min, max),
            cpal::SupportedBufferSize::Unknown => frames,
        };
        self.config.buffer_size = if frames == 0 { cpal::BufferSize::Default } else { cpal::BufferSize::Fixed(frames) };
        frames
    }

    /// On Windows, ask for WASAPI exclusive mode (REQ-CORE-008): lower latency, while other applications' sound
    /// is held off. Falls back to shared mode if the device refuses; elsewhere it does nothing.
    pub fn set_exclusive(&mut self, on: bool) {
        self.exclusive = on;
    }

    /// The rate to create the engine with.
    pub fn rate(&self) -> u32 {
        self.config.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.config.channels
    }

    /// Starts rendering `engine` (made at `rate()`) on the device's audio thread.
    pub fn start(self, engine: Engine) -> Result<Output, String> {
        let latency = Arc::new(AtomicU64::new(0f64.to_bits()));
        let frames = Arc::new(AtomicU64::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        #[allow(unused_mut)]
        let (mut engine, mut exclusive_error) = (engine, None);
        #[cfg(windows)]
        if self.exclusive {
            let want = self.asked_frames;
            let report = exclusive::Report { latency: Arc::clone(&latency), frames: Arc::clone(&frames), failed: Arc::clone(&failed) };
            match exclusive::start(engine, self.config.sample_rate, want, report).map_err(|e| *e) {
                Ok(stream) => {
                    let realtime_denied = Arc::new(AtomicBool::new(false));
                    return Ok(Output { _stream: Backend::Exclusive(stream), exclusive_error: None, latency, frames, failed, realtime_denied });
                }
                Err((Some(e), why)) => {
                    engine = e;
                    exclusive_error = Some(why);
                }
                Err((None, why)) => return Err(why),
            }
        }
        #[cfg(not(windows))]
        if self.exclusive {
            exclusive_error = Some("exclusive mode is only on Windows".into());
        }
        let realtime_denied = Arc::new(AtomicBool::new(false));
        let channels = self.config.channels as usize;
        let (lat, fr, fail, denied) = (Arc::clone(&latency), Arc::clone(&frames), Arc::clone(&failed), Arc::clone(&realtime_denied));
        let stream = self
            .device
            .build_output_stream(
                self.config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let t = info.timestamp();
                    lat.store(t.playback.duration_since(t.callback).as_secs_f64().to_bits(), Ordering::Relaxed);
                    fr.store((out.len() / channels) as u64, Ordering::Relaxed);
                    engine.render_channels(out, channels);
                },
                // Not getting real-time priority (or Android's low-latency mode) is worth knowing but not a failure.
                move |e: cpal::Error| match e.kind() {
                    cpal::ErrorKind::RealtimeDenied => denied.store(true, Ordering::Relaxed),
                    _ => fail.store(true, Ordering::Relaxed),
                },
                None,
            )
            .map_err(|e| shared_error(e.to_string(), &exclusive_error))?;
        stream.play().map_err(|e| shared_error(e.to_string(), &exclusive_error))?;
        Ok(Output { _stream: Backend::Cpal(stream), exclusive_error, latency, frames, failed, realtime_denied })
    }
}

impl Output {
    /// Seconds from a callback to its first sample reaching the device, as the backend last reported it
    /// (0 until the first callback). Set it as the clock's `output_latency`.
    pub fn latency(&self) -> f64 {
        f64::from_bits(self.latency.load(Ordering::Relaxed))
    }

    /// Whether the device plays in exclusive mode.
    pub fn exclusive(&self) -> bool {
        #[cfg(windows)]
        return matches!(self._stream, Backend::Exclusive(_));
        #[cfg(not(windows))]
        false
    }

    /// Why exclusive mode was asked for but not used.
    pub fn exclusive_error(&self) -> Option<&str> {
        self.exclusive_error.as_deref()
    }

    /// Frames in the last callback (0 until the first).
    pub fn callback_frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// True if the audio thread did not get real-time priority, or Android's low-latency mode.
    pub fn realtime_denied(&self) -> bool {
        self.realtime_denied.load(Ordering::Relaxed)
    }

    /// True once the backend reported an error (e.g. the device went away).
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

/// A shared-mode failure, with why exclusive mode was refused first: usually another application holds the
/// device in exclusive mode, which keeps everyone else out.
fn shared_error(e: String, exclusive: &Option<String>) -> String {
    match exclusive {
        Some(why) => format!("{e} (exclusive mode was refused first: {why})"),
        None => e,
    }
}
