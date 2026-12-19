//! Device output: plays an `Engine` straight to the OS default output device through cpal (REQ-CORE-006,
//! ADR-0002). Build with the `device` feature.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::engine::Engine;

/// The default output device and the f32 config cuewerk will open it with.
pub struct Device {
    device: cpal::Device,
    config: cpal::StreamConfig,
    buffers: cpal::SupportedBufferSize,
}

/// A running output stream; dropping it stops the sound.
pub struct Output {
    _stream: cpal::Stream,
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
        Ok(Device { device, buffers: *config.buffer_size(), config: config.config() })
    }

    /// Asks for `frames` per callback (smaller is lower latency, but risks dropouts), clamped to what the device
    /// reports; 0 keeps the OS default. Returns the frames that will be asked for, or 0 for the default.
    pub fn set_buffer_frames(&mut self, frames: u32) -> u32 {
        let frames = match self.buffers {
            _ if frames == 0 => 0,
            cpal::SupportedBufferSize::Range { min, max } => frames.clamp(min, max),
            cpal::SupportedBufferSize::Unknown => frames,
        };
        self.config.buffer_size = if frames == 0 { cpal::BufferSize::Default } else { cpal::BufferSize::Fixed(frames) };
        frames
    }

    /// The rate to create the engine with.
    pub fn rate(&self) -> u32 {
        self.config.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.config.channels
    }

    /// Starts rendering `engine` (made at `rate()`) on the device's audio thread.
    pub fn start(self, mut engine: Engine) -> Result<Output, String> {
        let latency = Arc::new(AtomicU64::new(0f64.to_bits()));
        let frames = Arc::new(AtomicU64::new(0));
        let failed = Arc::new(AtomicBool::new(false));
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
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Output { _stream: stream, latency, frames, failed, realtime_denied })
    }
}

impl Output {
    /// Seconds from a callback to its first sample reaching the device, as the backend last reported it
    /// (0 until the first callback). Set it as the clock's `output_latency`.
    pub fn latency(&self) -> f64 {
        f64::from_bits(self.latency.load(Ordering::Relaxed))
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
