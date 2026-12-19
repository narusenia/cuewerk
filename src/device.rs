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
}

/// A running output stream; dropping it stops the sound.
pub struct Output {
    _stream: cpal::Stream,
    latency: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
}

impl Device {
    /// The default output device at its default rate, as 32-bit float.
    pub fn default_output() -> Result<Device, String> {
        let device = cpal::default_host().default_output_device().ok_or("no output device")?;
        let default = device.default_output_config().map_err(|e| e.to_string())?;
        let config = if default.sample_format() == cpal::SampleFormat::F32 {
            default.config()
        } else {
            // Some backends (e.g. ALSA) default to integers; take an f32 config at the same rate.
            device
                .supported_output_configs()
                .map_err(|e| e.to_string())?
                .filter(|c| c.sample_format() == cpal::SampleFormat::F32)
                .find_map(|c| c.try_with_sample_rate(default.sample_rate()))
                .ok_or("the output device has no 32-bit float format")?
                .config()
        };
        Ok(Device { device, config })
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
        let failed = Arc::new(AtomicBool::new(false));
        let channels = self.config.channels as usize;
        let (lat, fail) = (Arc::clone(&latency), Arc::clone(&failed));
        let stream = self
            .device
            .build_output_stream(
                self.config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let t = info.timestamp();
                    lat.store(t.playback.duration_since(t.callback).as_secs_f64().to_bits(), Ordering::Relaxed);
                    engine.render_channels(out, channels);
                },
                move |_| fail.store(true, Ordering::Relaxed),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Output { _stream: stream, latency, failed })
    }
}

impl Output {
    /// Seconds from a callback to its first sample reaching the device, as the backend last reported it
    /// (0 until the first callback). Set it as the clock's `output_latency`.
    pub fn latency(&self) -> f64 {
        f64::from_bits(self.latency.load(Ordering::Relaxed))
    }

    /// True once the backend reported an error (e.g. the device went away).
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}
