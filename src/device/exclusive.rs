//! WASAPI exclusive mode (REQ-CORE-008): Windows' shared mode runs in 10 ms periods on common drivers, about
//! 31 ms of output latency; exclusive mode takes the device alone, down to its minimum period (often 3 ms).
//! Event-driven: each event, the whole buffer is rendered. The engine goes back to the caller if opening fails,
//! so it can fall back to shared mode.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HANDLE, S_OK, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject};
use windows::core::{GUID, w};

use crate::engine::Engine;

#[derive(Clone, Copy)]
enum Sample {
    F32,
    I32,
    I16,
}

/// The audio thread; dropping it stops the sound.
pub(super) struct Stream {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What the stream reports back, shared with `Output`.
pub(super) struct Report {
    pub latency: Arc<AtomicU64>,
    pub frames: Arc<AtomicU64>,
    pub failed: Arc<AtomicBool>,
}

/// Opens the default output in exclusive mode at `rate` with `want_frames` a period (0: the device minimum) and
/// starts rendering `engine`. On failure the engine comes back with the reason, unless the thread itself died.
pub(super) fn start(engine: Engine, rate: u32, want_frames: u32, report: Report) -> Result<Stream, Box<(Option<Engine>, String)>> {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Result<(), (Engine, String)>>();
    let st = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("cuewerk-wasapi".into())
        .spawn(move || {
            let mut engine = engine;
            // SAFETY: COM and WASAPI calls on this thread only; every object is dropped before CoUninitialize.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    let _ = tx.send(Err((engine, "COM did not initialize".into())));
                    return;
                }
                match open(rate, want_frames) {
                    Ok(mut dev) => {
                        report.latency.store(dev.latency.to_bits(), Ordering::Relaxed);
                        let _ = tx.send(Ok(()));
                        run(&mut dev, &mut engine, &st, &report);
                        dev.close();
                    }
                    Err(e) => {
                        let _ = tx.send(Err((engine, e)));
                    }
                }
                CoUninitialize();
            }
        })
        .map_err(|e| Box::new((None, e.to_string())))?;
    match rx.recv() {
        Ok(Ok(())) => Ok(Stream { stop, thread: Some(thread) }),
        Ok(Err((engine, e))) => {
            let _ = thread.join();
            Err(Box::new((Some(engine), e)))
        }
        Err(_) => Err(Box::new((None, "the exclusive-mode audio thread stopped".into()))),
    }
}

struct Open {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: HANDLE,
    task: HANDLE,
    frames: u32,
    channels: usize,
    sample: Sample,
    latency: f64,
}

impl Open {
    unsafe fn close(self) {
        // SAFETY: the handles were made in `open` and are closed once.
        unsafe {
            let _ = self.client.Stop();
            if !self.task.is_invalid() {
                let _ = AvRevertMmThreadCharacteristics(self.task);
            }
            let _ = CloseHandle(self.event);
        }
    }
}

fn format(rate: u32, channels: u16, mask: u32, bits: u16, valid: u16, sub: GUID) -> WAVEFORMATEXTENSIBLE {
    let block = channels * bits / 8;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * block as u32,
            nBlockAlign: block,
            wBitsPerSample: bits,
            cbSize: 22,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: valid },
        dwChannelMask: mask,
        SubFormat: sub,
    }
}

/// A readable reason: WASAPI's own codes have no system message.
fn why(e: windows::core::Error) -> String {
    match e.code() {
        AUDCLNT_E_DEVICE_IN_USE => "another application holds the device in exclusive mode".into(),
        AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED => "exclusive mode is turned off in the device's Windows settings".into(),
        AUDCLNT_E_UNSUPPORTED_FORMAT => "the device takes no such format in exclusive mode".into(),
        c => match e.message() {
            m if m.is_empty() => format!("WASAPI error {:#010x}", c.0 as u32),
            m => m,
        },
    }
}

unsafe fn open(rate: u32, want_frames: u32) -> Result<Open, String> {
    let e = why;
    // SAFETY: plain WASAPI setup on a COM-initialized thread; the mix format is freed after use.
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(e)?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(e)?;
        let mut client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(e)?;

        // Channels and speaker layout as the device mixes them; the rate must be the engine's.
        let mix = client.GetMixFormat().map_err(e)?;
        let channels = (*mix).nChannels;
        let mask = if (*mix).wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16 { (*mix.cast::<WAVEFORMATEXTENSIBLE>()).dwChannelMask } else { 0 };
        CoTaskMemFree(Some(mix.cast()));

        let candidates = [
            (Sample::F32, 32, 32, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT),
            (Sample::I32, 32, 24, KSDATAFORMAT_SUBTYPE_PCM),
            (Sample::I32, 32, 32, KSDATAFORMAT_SUBTYPE_PCM),
            (Sample::I16, 16, 16, KSDATAFORMAT_SUBTYPE_PCM),
        ];
        let (sample, fmt) = candidates
            .into_iter()
            .map(|(s, bits, valid, sub)| (s, format(rate, channels, mask, bits, valid, sub)))
            .find(|(_, f)| client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &f.Format, None) == S_OK)
            .ok_or_else(|| format!("the device takes no float or integer format at {rate} Hz in exclusive mode"))?;

        let mut min = 0i64;
        client.GetDevicePeriod(None, Some(&mut min)).map_err(e)?;
        let mut period = if want_frames > 0 { (want_frames as i64 * 10_000_000 / rate as i64).max(min) } else { min };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        match client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, flags, period, period, &fmt.Format, None) {
            Err(err) if err.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => {
                // Retry with the period the device aligned the buffer to, on a fresh client.
                let n = client.GetBufferSize().map_err(e)?;
                period = (10_000_000.0 * n as f64 / rate as f64 + 0.5) as i64;
                client = dev.Activate(CLSCTX_ALL, None).map_err(e)?;
                client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, flags, period, period, &fmt.Format, None).map_err(e)?;
            }
            r => r.map_err(e)?,
        }
        let event = CreateEventW(None, false, false, None).map_err(e)?;
        client.SetEventHandle(event).map_err(e)?;
        let frames = client.GetBufferSize().map_err(e)?;
        let render: IAudioRenderClient = client.GetService().map_err(e)?;
        render.GetBuffer(frames).map_err(e)?;
        render.ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32).map_err(e)?;
        // One buffer queued ahead of the one playing, plus what the device adds.
        let latency = client.GetStreamLatency().map_err(e)? as f64 / 1e7 + frames as f64 / rate as f64;
        let mut index = 0;
        let task = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index).unwrap_or_default();
        client.Start().map_err(e)?;
        Ok(Open { client, render, event, task, frames, channels: channels as usize, sample, latency })
    }
}

/// The render loop. The scratch buffer is made once, before the first event.
unsafe fn run(dev: &mut Open, engine: &mut Engine, stop: &AtomicBool, report: &Report) {
    let n = dev.frames as usize * dev.channels;
    let mut scratch = vec![0f32; n];
    report.frames.store(dev.frames as u64, Ordering::Relaxed);
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: the event and clients live in `dev`; the buffer holds `frames` frames of the chosen format.
        unsafe {
            if WaitForSingleObject(dev.event, 2000) != WAIT_OBJECT_0 {
                report.failed.store(true, Ordering::Relaxed);
                return;
            }
            let Ok(buf) = dev.render.GetBuffer(dev.frames) else {
                report.failed.store(true, Ordering::Relaxed);
                return;
            };
            engine.render_channels(&mut scratch, dev.channels);
            match dev.sample {
                Sample::F32 => std::ptr::copy_nonoverlapping(scratch.as_ptr(), buf.cast::<f32>(), n),
                Sample::I32 => {
                    let out = std::slice::from_raw_parts_mut(buf.cast::<i32>(), n);
                    for (o, s) in out.iter_mut().zip(&scratch) {
                        *o = (s.clamp(-1.0, 1.0) as f64 * i32::MAX as f64) as i32;
                    }
                }
                Sample::I16 => {
                    let out = std::slice::from_raw_parts_mut(buf.cast::<i16>(), n);
                    for (o, s) in out.iter_mut().zip(&scratch) {
                        *o = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    }
                }
            }
            if dev.render.ReleaseBuffer(dev.frames, 0).is_err() {
                report.failed.store(true, Ordering::Relaxed);
                return;
            }
        }
    }
}
