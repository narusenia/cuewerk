//! Sound files as stereo f32 clips: decoded into memory, or streamed ahead on a worker thread (REQ-CORE-004, ADR-0010).
//!
//! A streamed clip keeps its first seconds in memory (the head), so any section can start at once,
//! and a window of blocks past the playing position that a worker fills. The audio thread reads blocks
//! through a sequence lock and never waits: a block that is not ready plays as silence and counts an underrun.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use crate::pack::Pack;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Frames per streamed block.
const BLOCK: u64 = 4096;
/// Blocks in a streamed clip's window (about 2.7 s at 48 kHz).
const WINDOW: usize = 32;
const EMPTY: u64 = u64::MAX;

/// A stereo, interleaved clip at the engine's sample rate.
#[derive(Clone)]
pub enum Clip {
    Memory(Arc<[f32]>),
    Stream(Arc<StreamClip>),
}

impl Clip {
    /// How many holders share this clip's data.
    fn users(&self) -> usize {
        match self {
            Clip::Memory(d) => Arc::strong_count(d),
            Clip::Stream(s) => Arc::strong_count(s),
        }
    }

    pub fn frames(&self) -> u64 {
        match self {
            Clip::Memory(d) => d.len() as u64 / 2,
            Clip::Stream(s) => s.frames,
        }
    }

    /// Audio thread: writes frames `from..from + out.len() / 2` into `out`, silence past the end.
    /// Returns false when a streamed block was not ready (an underrun).
    pub fn read(&self, from: u64, out: &mut [f32]) -> bool {
        match self {
            Clip::Memory(d) => {
                let start = ((from * 2) as usize).min(d.len());
                let n = (d.len() - start).min(out.len());
                out[..n].copy_from_slice(&d[start..start + n]);
                out[n..].fill(0.0);
                true
            }
            Clip::Stream(s) => s.read(from, out),
        }
    }
}

pub struct StreamClip {
    path: PathBuf,
    frames: u64,
    head: Box<[f32]>,
    head_frames: u64,
    slots: Box<[Slot]>,
    /// The frame the audio thread is reading, `EMPTY` before it starts.
    need: AtomicU64,
    underruns: AtomicU64,
    decoder: Mutex<Option<SeqDecoder>>,
    pack: Option<Arc<Pack>>,
}

struct Slot {
    tag: AtomicU64,
    data: Box<[AtomicU32]>,
}

impl StreamClip {
    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    fn read(&self, from: u64, out: &mut [f32]) -> bool {
        self.need.store(from, Ordering::Relaxed);
        let mut ok = true;
        let mut f = from;
        let mut o = 0;
        while o < out.len() {
            let left = (out.len() - o) / 2;
            if f >= self.frames {
                out[o..].fill(0.0);
                break;
            }
            if f < self.head_frames {
                let n = left.min((self.head_frames - f) as usize);
                out[o..o + n * 2].copy_from_slice(&self.head[f as usize * 2..(f as usize + n) * 2]);
                f += n as u64;
                o += n * 2;
                continue;
            }
            let k = f / BLOCK;
            let in_block = (f - k * BLOCK) as usize;
            let n = left.min(BLOCK as usize - in_block).min((self.frames - f) as usize);
            let dst = &mut out[o..o + n * 2];
            let slot = &self.slots[k as usize % WINDOW];
            if slot.tag.load(Ordering::Acquire) == k {
                for (d, s) in dst.iter_mut().zip(&slot.data[in_block * 2..]) {
                    *d = f32::from_bits(s.load(Ordering::Relaxed));
                }
                fence(Ordering::Acquire);
                if slot.tag.load(Ordering::Relaxed) != k {
                    dst.fill(0.0);
                    ok = false;
                }
            } else {
                dst.fill(0.0);
                ok = false;
            }
            f += n as u64;
            o += n * 2;
        }
        if !ok {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }
        ok
    }

    /// Worker: decodes the blocks of the window ahead of the reading position that are not there yet.
    fn fill(&self) {
        let need = self.need.load(Ordering::Relaxed);
        if need == EMPTY || need >= self.frames {
            return;
        }
        let mut guard = self.decoder.lock().unwrap();
        let mut tmp = vec![0.0f32; BLOCK as usize * 2];
        let first = need.max(self.head_frames) / BLOCK;
        for k in first..first + WINDOW as u64 {
            let start = k * BLOCK;
            if start >= self.frames {
                break;
            }
            let slot = &self.slots[k as usize % WINDOW];
            if slot.tag.load(Ordering::Relaxed) == k {
                continue;
            }
            if guard.is_none() {
                match SeqDecoder::open(&self.path, self.pack.clone()) {
                    Ok(d) => *guard = Some(d),
                    Err(_) => return, // the file vanished or broke since it was loaded: keep underrunning
                }
            }
            guard.as_mut().unwrap().read(start, &mut tmp);
            slot.tag.store(EMPTY, Ordering::Relaxed);
            fence(Ordering::Release);
            for (d, s) in slot.data.iter().zip(&tmp) {
                d.store(s.to_bits(), Ordering::Relaxed);
            }
            slot.tag.store(k, Ordering::Release);
        }
    }
}

type CacheKey = (std::time::SystemTime, u64, u64, u64);

/// Loads clips at one sample rate and keeps streamed clips filled.
pub struct Library {
    rate: u32,
    /// Files longer than this stream; shorter ones load into memory.
    pub stream_over_secs: f64,
    /// Seconds of every streamed file kept in memory.
    pub head_secs: f64,
    streams: Mutex<Vec<Weak<StreamClip>>>,
    stop: Arc<AtomicBool>,
    /// Open cwpacks; files under a pack's path are read from it (ADR-0016).
    packs: Mutex<Vec<Arc<Pack>>>,
    pack_key: Mutex<Option<[u8; 32]>>,
    /// Opened files by path, with the modification time, size and streaming settings they were opened with:
    /// a reload reuses unchanged ones.
    cache: Mutex<std::collections::HashMap<PathBuf, (CacheKey, Clip)>>,
}

impl Library {
    pub fn new(rate: u32) -> Library {
        Library {
            rate,
            stream_over_secs: 10.0,
            head_secs: 1.0,
            streams: Mutex::new(vec![]),
            stop: Arc::new(AtomicBool::new(false)),
            packs: Mutex::new(vec![]),
            pack_key: Mutex::new(None),
            cache: Mutex::new(Default::default()),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The key for packs encrypted with `Cipher::Key`.
    pub fn set_pack_key(&self, key: Option<[u8; 32]>) {
        *self.pack_key.lock().unwrap() = key;
    }

    /// Opens (or opens again, after it changed) the pack at `path`, so that files under it read from it.
    pub fn mount(&self, path: &Path) -> Result<Arc<Pack>, String> {
        let pack = Arc::new(Pack::open(path, *self.pack_key.lock().unwrap())?);
        let mut packs = self.packs.lock().unwrap();
        packs.retain(|p| p.path() != path);
        packs.push(Arc::clone(&pack));
        Ok(pack)
    }

    fn pack_for(&self, path: &Path) -> Option<Arc<Pack>> {
        self.packs.lock().unwrap().iter().find(|p| path.starts_with(p.path())).cloned()
    }

    /// Opens a WAV, FLAC or Ogg Vorbis file, or one in a mounted pack. A file at another sample rate is
    /// resampled once, here, and kept in memory.
    pub fn open(&self, path: &Path) -> Result<Clip, String> {
        let pack = self.pack_for(path);
        // Files in packs are not cached: a changed pack is opened afresh.
        let key = match pack {
            None => std::fs::metadata(path)
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len(), self.stream_over_secs.to_bits(), self.head_secs.to_bits()))),
            Some(_) => None,
        };
        if let Some(key) = key {
            let mut cache = self.cache.lock().unwrap();
            // Forget clips nothing else holds any more (from files a reload dropped).
            cache.retain(|_, (_, c)| c.users() > 1);
            if let Some((k, c)) = cache.get(path)
                && *k == key
            {
                return Ok(c.clone());
            }
        }
        let clip = self.open_fresh(path, pack)?;
        if let Some(key) = key {
            self.cache.lock().unwrap().insert(path.to_path_buf(), (key, clip.clone()));
        }
        Ok(clip)
    }

    fn open_fresh(&self, path: &Path, pack: Option<Arc<Pack>>) -> Result<Clip, String> {
        let mut dec = SeqDecoder::open(path, pack.clone())?;
        let long = dec.frames.is_some_and(|f| f as f64 > self.stream_over_secs * dec.rate as f64);
        if dec.rate != self.rate || !long {
            let mut data = dec.read_all();
            if dec.rate != self.rate {
                data = resample(&data, dec.rate, self.rate).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            return Ok(Clip::Memory(data.into()));
        }
        // shortcut: needs the frame count from the header (WAV and FLAC have it); decode fully if a format lacks it.
        let frames = dec.frames.unwrap();
        let head_frames = ((self.head_secs * self.rate as f64) as u64).div_ceil(BLOCK).max(1) * BLOCK;
        let head_frames = head_frames.min(frames);
        let mut head = vec![0.0; head_frames as usize * 2];
        dec.read(0, &mut head);
        let slots = (0..WINDOW)
            .map(|_| Slot { tag: AtomicU64::new(EMPTY), data: (0..BLOCK * 2).map(|_| AtomicU32::new(0)).collect() })
            .collect();
        let clip = Arc::new(StreamClip {
            path: path.to_path_buf(),
            frames,
            head: head.into(),
            head_frames,
            slots,
            need: AtomicU64::new(EMPTY),
            underruns: AtomicU64::new(0),
            decoder: Mutex::new(Some(dec)),
            pack,
        });
        self.streams.lock().unwrap().push(Arc::downgrade(&clip));
        Ok(Clip::Stream(clip))
    }

    /// Fills every streamed clip's window once. Offline rendering calls this between blocks; `spawn_worker` loops it.
    pub fn pump(&self) {
        let live: Vec<Arc<StreamClip>> = {
            let mut s = self.streams.lock().unwrap();
            s.retain(|w| w.strong_count() > 0);
            s.iter().filter_map(Weak::upgrade).collect()
        };
        for c in live {
            c.fill();
        }
    }

    /// Starts a thread that keeps streamed clips filled until the returned guard is dropped.
    pub fn spawn_worker(self: &Arc<Self>) -> Worker {
        let lib = Arc::clone(self);
        let stop = Arc::clone(&self.stop);
        stop.store(false, Ordering::Relaxed);
        let handle = std::thread::Builder::new()
            .name("cuewerk-stream".into())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    lib.pump();
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
            .expect("spawn stream worker");
        Worker { stop: Arc::clone(&self.stop), handle: Some(handle) }
    }
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn resample(data: &[f32], from: u32, to: u32) -> Result<Vec<f32>, String> {
    let frames = data.len() / 2;
    let mut r = Fft::<f32>::new(from as usize, to as usize, 1024, 2, FixedSync::Both).map_err(|e| e.to_string())?;
    let input = InterleavedSlice::new(data, 2, frames).map_err(|e| e.to_string())?;
    Ok(r.process_all(&input, frames, None).map_err(|e| e.to_string())?.take_data())
}

/// Decodes a whole file into stereo frames at its own rate (for packing).
#[cfg(feature = "encode")]
pub(crate) fn decode_file(path: &Path) -> Result<(u32, Vec<f32>), String> {
    let mut d = SeqDecoder::open(path, None)?;
    Ok((d.rate, d.read_all()))
}

/// Decodes a file front to back into stereo frames.
struct SeqDecoder {
    path: PathBuf,
    pack: Option<Arc<Pack>>,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    rate: u32,
    frames: Option<u64>,
    /// Frame index of `pending[0]`.
    pos: u64,
    pending: Vec<f32>,
    scratch: Vec<f32>,
}

impl SeqDecoder {
    fn open(path: &Path, pack: Option<Arc<Pack>>) -> Result<SeqDecoder, String> {
        let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let mut hint = Hint::new();
        let source: Box<dyn symphonia::core::io::MediaSource> = match &pack {
            // Packed files keep their source names but not their formats: probe the content.
            Some(p) => Box::new(Pack::reader(p, path)?),
            None => {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    hint.with_extension(ext);
                }
                Box::new(File::open(path).map_err(|e| err(&e))?)
            }
        };
        let mss = MediaSourceStream::new(source, Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| err(&e))?;
        let track = format.default_track(TrackType::Audio).ok_or_else(|| err(&"no audio track"))?;
        let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(|| err(&"not audio"))?;
        let rate = params.sample_rate.ok_or_else(|| err(&"unknown sample rate"))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|e| err(&e))?;
        Ok(SeqDecoder {
            path: path.to_path_buf(),
            pack,
            track: track.id,
            frames: track.num_frames,
            rate,
            format,
            decoder,
            pos: 0,
            pending: vec![],
            scratch: vec![],
        })
    }

    /// Decodes the next packet onto `pending`. False at the end of the file.
    fn decode_next(&mut self) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                _ => return false,
            };
            if packet.track_id != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    let ch = buf.spec().channels().count();
                    self.scratch.resize(buf.samples_interleaved(), 0.0);
                    buf.copy_to_slice_interleaved(&mut self.scratch);
                    // The decoder has already dropped the encoder delay and padding (Vorbis): lengths stay exact.
                    for f in self.scratch.chunks_exact(ch.max(1)) {
                        let (l, r) = if ch >= 2 { (f[0], f[1]) } else { (f[0], f[0]) };
                        self.pending.extend_from_slice(&[l, r]);
                    }
                    return true;
                }
                Err(SymError::DecodeError(_)) => continue,
                Err(_) => return false,
            }
        }
    }

    /// Fills `out` with frames from `start` on, silence past the end. Reopens the file to go backwards.
    fn read(&mut self, start: u64, out: &mut [f32]) {
        if start < self.pos
            && let Ok(d) = SeqDecoder::open(&self.path, self.pack.clone())
        {
            *self = d;
        }
        let need_end = start + out.len() as u64 / 2;
        while self.pos + (self.pending.len() as u64 / 2) < need_end && self.decode_next() {}
        // Drop what is before `start`; copy what we have.
        let skip = ((start.saturating_sub(self.pos)) as usize * 2).min(self.pending.len());
        let have = (self.pending.len() - skip).min(out.len());
        out[..have].copy_from_slice(&self.pending[skip..skip + have]);
        out[have..].fill(0.0);
        let consumed = skip + have;
        self.pending.drain(..consumed);
        self.pos += consumed as u64 / 2;
    }

    fn read_all(&mut self) -> Vec<f32> {
        while self.decode_next() {}
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize, f: impl Fn(usize, usize) -> f32) {
        let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..frames {
            for c in 0..channels as usize {
                w.write_sample(f(i, c)).unwrap();
            }
        }
        w.finalize().unwrap();
    }

    fn render(clip: &Clip, lib: &Library, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; clip.frames() as usize * 2];
        for (i, chunk) in out.chunks_mut(block * 2).enumerate() {
            lib.pump();
            assert!(clip.read((i * block) as u64, chunk), "underrun at block {i}");
        }
        out
    }

    #[test]
    fn unchanged_files_are_opened_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_wav(&path, 8000, 2, 100, |_, _| 0.5);
        let lib = Library::new(8000);
        let same = |a: &Clip, b: &Clip| matches!((a, b), (Clip::Memory(x), Clip::Memory(y)) if Arc::ptr_eq(x, y));
        let a = lib.open(&path).unwrap();
        assert!(same(&a, &lib.open(&path).unwrap()));
        write_wav(&path, 8000, 2, 120, |_, _| 0.25);
        let b = lib.open(&path).unwrap();
        assert!(!same(&a, &b) && b.frames() == 120);
    }

    #[test]
    fn streamed_matches_memory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_wav(&path, 48000, 2, 48000 * 3 + 17, |i, c| ((i * 7 + c * 3) % 1000) as f32 / 1000.0);
        let mut lib = Library::new(48000);
        lib.stream_over_secs = 1.0;
        let streamed = lib.open(&path).unwrap();
        assert!(matches!(streamed, Clip::Stream(_)));
        lib.stream_over_secs = 100.0;
        let memory = lib.open(&path).unwrap();
        assert!(matches!(memory, Clip::Memory(_)));
        // An odd block size crosses head and block edges at different points.
        assert!(render(&streamed, &lib, 1000) == render(&memory, &lib, 1000));
        // Back to the start (a loop) and through again.
        assert!(render(&streamed, &lib, 777) == render(&memory, &lib, 777));
    }

    #[test]
    fn mono_becomes_stereo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.wav");
        write_wav(&path, 48000, 1, 10, |i, _| i as f32 / 10.0);
        let lib = Library::new(48000);
        let Clip::Memory(d) = lib.open(&path).unwrap() else { panic!() };
        assert_eq!(&d[..6], &[0.0, 0.0, 0.1, 0.1, 0.2, 0.2]);
    }

    #[test]
    fn other_rate_is_resampled_to_length_and_pitch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.wav");
        // 1 s of 441 Hz at 44.1 kHz.
        write_wav(&path, 44100, 2, 44100, |i, _| (i as f32 * 441.0 * std::f32::consts::TAU / 44100.0).sin());
        let lib = Library::new(48000);
        let clip = lib.open(&path).unwrap();
        assert!((clip.frames() as i64 - 48000).abs() <= 1, "{} frames", clip.frames());
        let Clip::Memory(d) = clip else { panic!() };
        let left: Vec<f32> = d.iter().step_by(2).copied().collect();
        let rises = left[1000..47000].windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        // 46000 frames at 48 kHz hold 46000 * 441 / 48000 = 422.6 cycles.
        assert!((rises as i64 - 423).abs() <= 1, "{rises} rising zero crossings");
    }
}
