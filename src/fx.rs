//! Bus effects (REQ-CORE-003, ADR-0003). All buffers are allocated when an effect is built, never while processing.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

pub fn db_to_lin(db: f32) -> f32 {
    if db <= -80.0 { 0.0 } else { 10f32.powf(db / 20.0) }
}

fn coef(ms: f32, rate: f32) -> f32 {
    if ms <= 0.0 { 0.0 } else { (-1.0 / (ms * 0.001 * rate)).exp() }
}

/// Feed-forward compressor with a peak detector, keyed by another signal for ducking.
pub struct Compressor {
    threshold_db: f32,
    slope: f32,
    attack: f32,
    release: f32,
    env: f32,
}

impl Compressor {
    pub fn new(rate: u32, threshold_db: f32, ratio: f32, attack_ms: f32, release_ms: f32) -> Compressor {
        let r = rate as f32;
        Compressor { threshold_db, slope: 1.0 - 1.0 / ratio, attack: coef(attack_ms, r), release: coef(release_ms, r), env: 0.0 }
    }

    /// Compresses `buf` by the level of `key` (the same length; pass `buf`'s own copy to compress by itself).
    pub fn process(&mut self, buf: &mut [f32], key: &[f32]) {
        for (fr, k) in buf.as_chunks_mut::<2>().0.iter_mut().zip(key.as_chunks::<2>().0) {
            let peak = k[0].abs().max(k[1].abs());
            let c = if peak > self.env { self.attack } else { self.release };
            self.env = c * self.env + (1.0 - c) * peak;
            let over = 20.0 * self.env.max(1e-9).log10() - self.threshold_db;
            if over > 0.0 {
                let g = db_to_lin(-over * self.slope);
                fr[0] *= g;
                fr[1] *= g;
            }
        }
    }
}

/// RBJ biquad filter types (Audio EQ Cookbook).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FilterKind {
    Lowpass,
    Highpass,
    LowShelf,
    HighShelf,
    /// A bell around the frequency (EQ).
    Peak,
}

/// RBJ biquad, stereo. The frequency glides; gain and Q change at once.
pub struct Filter {
    kind: FilterKind,
    gain_db: f32,
    q: f32,
    rate: f32,
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
    pub cutoff: f32,
    /// Where `glide_to` is heading; the cutoff follows it in steps of `GLIDE_STEP` frames.
    target: f32,
    /// Fraction of the way (in log frequency) covered per step: about a 20 ms time constant.
    glide: f32,
    processed: bool,
    /// Frames left before the next glide step; counted across calls, so any block size renders the same.
    to_step: usize,
}

const GLIDE_STEP: usize = 32;

impl Filter {
    pub fn new(rate: u32, kind: FilterKind, cutoff: f32, gain_db: f32, q: f32) -> Filter {
        let glide = 1.0 - (-(GLIDE_STEP as f32) / (0.02 * rate as f32)).exp();
        let mut l = Filter {
            kind,
            gain_db,
            q,
            rate: rate as f32,
            b: [1.0, 0.0, 0.0],
            a: [0.0, 0.0],
            z: [[0.0; 2]; 2],
            cutoff: 0.0,
            target: cutoff,
            glide,
            processed: false,
            to_step: 0,
        };
        l.set_cutoff(cutoff);
        l
    }

    pub fn lowpass(rate: u32, cutoff: f32) -> Filter {
        Filter::new(rate, FilterKind::Lowpass, cutoff, 0.0, std::f32::consts::FRAC_1_SQRT_2)
    }

    pub fn kind(&self) -> FilterKind {
        self.kind
    }

    pub fn set_gain(&mut self, db: f32) {
        self.gain_db = db;
        self.set_cutoff(self.cutoff);
    }

    pub fn set_q(&mut self, q: f32) {
        self.q = q.max(0.05);
        self.set_cutoff(self.cutoff);
    }

    /// Moves the cutoff to `hz` smoothly, so parameter sweeps do not zipper. Before any audio it jumps.
    pub fn glide_to(&mut self, hz: f32) {
        self.target = hz;
        if !self.processed {
            self.set_cutoff(hz);
        }
    }

    pub fn set_cutoff(&mut self, hz: f32) {
        self.cutoff = hz;
        let hz = hz.clamp(10.0, self.rate * 0.49);
        let w = std::f32::consts::TAU * hz / self.rate;
        let alpha = w.sin() / (2.0 * self.q);
        let cos = w.cos();
        let a = 10f32.powf(self.gain_db / 40.0);
        let sq = 2.0 * a.sqrt() * alpha;
        let (b, a) = match self.kind {
            FilterKind::Lowpass => ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            FilterKind::Highpass => ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            FilterKind::Peak => ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a]),
            FilterKind::LowShelf => (
                [a * ((a + 1.0) - (a - 1.0) * cos + sq), 2.0 * a * ((a - 1.0) - (a + 1.0) * cos), a * ((a + 1.0) - (a - 1.0) * cos - sq)],
                [(a + 1.0) + (a - 1.0) * cos + sq, -2.0 * ((a - 1.0) + (a + 1.0) * cos), (a + 1.0) + (a - 1.0) * cos - sq],
            ),
            FilterKind::HighShelf => (
                [a * ((a + 1.0) + (a - 1.0) * cos + sq), -2.0 * a * ((a - 1.0) + (a + 1.0) * cos), a * ((a + 1.0) + (a - 1.0) * cos - sq)],
                [(a + 1.0) - (a - 1.0) * cos + sq, 2.0 * ((a - 1.0) - (a + 1.0) * cos), (a + 1.0) - (a - 1.0) * cos - sq],
            ),
        };
        self.b = [b[0] / a[0], b[1] / a[0], b[2] / a[0]];
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        self.processed = true;
        let mut buf = buf;
        while buf.len() >= 2 {
            if self.to_step == 0 {
                self.to_step = GLIDE_STEP;
                if self.cutoff != self.target {
                    let (c, t) = (self.cutoff.max(1.0).ln(), self.target.max(1.0).ln());
                    let next = if (t - c).abs() < 1e-3 { self.target } else { (c + (t - c) * self.glide).exp() };
                    self.set_cutoff(next);
                }
            }
            let n = self.to_step.min(buf.len() / 2);
            let (now, rest) = buf.split_at_mut(n * 2);
            self.filter(now);
            self.to_step -= n;
            buf = rest;
        }
    }

    fn filter(&mut self, buf: &mut [f32]) {
        for fr in buf.as_chunks_mut::<2>().0 {
            for (c, x) in fr.iter_mut().enumerate() {
                let z = &mut self.z[c];
                let y = self.b[0] * *x + z[0];
                z[0] = self.b[1] * *x - self.a[0] * y + z[1];
                z[1] = self.b[2] * *x - self.a[1] * y;
                *x = y;
            }
        }
    }
}

struct Comb {
    buf: Vec<f32>,
    i: usize,
    store: f32,
}

struct Allpass {
    buf: Vec<f32>,
    i: usize,
}

/// Freeverb: eight damped combs and four allpasses per channel, the right channel slightly detuned.
pub struct Reverb {
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
    feedback: f32,
    damp: f32,
    wet: f32,
    dry: f32,
}

impl Reverb {
    pub fn new(rate: u32, room: f32, damping: f32, wet: f32, dry: f32) -> Reverb {
        const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
        const SPREAD: usize = 23;
        let scale = |n: usize| ((n as f32 * rate as f32 / 44100.0) as usize).max(1);
        let chan = |spread: usize| {
            (
                COMBS.iter().map(|&n| Comb { buf: vec![0.0; scale(n + spread)], i: 0, store: 0.0 }).collect(),
                ALLPASSES.iter().map(|&n| Allpass { buf: vec![0.0; scale(n + spread)], i: 0 }).collect(),
            )
        };
        let (l_c, l_a) = chan(0);
        let (r_c, r_a) = chan(SPREAD);
        Reverb {
            combs: [l_c, r_c],
            allpasses: [l_a, r_a],
            feedback: room.clamp(0.0, 1.0) * 0.28 + 0.7,
            damp: damping.clamp(0.0, 1.0) * 0.4,
            wet,
            dry,
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for fr in buf.as_chunks_mut::<2>().0 {
            let input = (fr[0] + fr[1]) * 0.015;
            for c in 0..2 {
                let mut out = 0.0;
                for comb in &mut self.combs[c] {
                    let y = comb.buf[comb.i];
                    comb.store = y * (1.0 - self.damp) + comb.store * self.damp;
                    comb.buf[comb.i] = input + comb.store * self.feedback;
                    comb.i = (comb.i + 1) % comb.buf.len();
                    out += y;
                }
                for ap in &mut self.allpasses[c] {
                    let b = ap.buf[ap.i];
                    ap.buf[ap.i] = out + b * 0.5;
                    ap.i = (ap.i + 1) % ap.buf.len();
                    out = b - out;
                }
                fr[c] = fr[c] * self.dry + out * self.wet * 3.0;
            }
        }
    }
}

/// Peak limiter: instant attack, 50 ms release, and a hard ceiling so nothing passes over it.
pub struct Limiter {
    ceiling: f32,
    release: f32,
    env: f32,
}

impl Limiter {
    pub fn new(rate: u32, ceiling_db: f32) -> Limiter {
        Limiter { ceiling: db_to_lin(ceiling_db), release: coef(50.0, rate as f32), env: 0.0 }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for fr in buf.as_chunks_mut::<2>().0 {
            let peak = fr[0].abs().max(fr[1].abs());
            self.env = peak.max(self.env * self.release);
            if self.env > self.ceiling {
                let g = self.ceiling / self.env;
                fr[0] = (fr[0] * g).clamp(-self.ceiling, self.ceiling);
                fr[1] = (fr[1] * g).clamp(-self.ceiling, self.ceiling);
            }
        }
    }
}

/// The last samples of a bus (mono), written by the audio thread and read by the game for band levels.
pub struct SpectrumTap {
    rate: u32,
    ring: Box<[AtomicU32]>,
    head: AtomicUsize,
}

pub const SPECTRUM_SIZE: usize = 2048;

impl SpectrumTap {
    pub fn new(rate: u32) -> SpectrumTap {
        SpectrumTap { rate, ring: (0..SPECTRUM_SIZE).map(|_| AtomicU32::new(0)).collect(), head: AtomicUsize::new(0) }
    }

    pub fn push(&self, buf: &[f32]) {
        let mut h = self.head.load(Ordering::Relaxed);
        for fr in buf.as_chunks::<2>().0 {
            self.ring[h % SPECTRUM_SIZE].store(((fr[0] + fr[1]) * 0.5).to_bits(), Ordering::Relaxed);
            h = h.wrapping_add(1);
        }
        self.head.store(h, Ordering::Release);
    }

    /// Peak amplitude per band, `count` bands spaced evenly in log frequency from `low` to `high` Hz.
    /// A full-scale sine reads about 1.0 in its band. Game thread only (allocates).
    pub fn bands(&self, count: usize, low: f32, high: f32) -> Vec<f32> {
        let h = self.head.load(Ordering::Acquire);
        let n = SPECTRUM_SIZE;
        let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
        let x: Vec<f32> = (0..n)
            .map(|i| f32::from_bits(self.ring[h.wrapping_add(i) % n].load(Ordering::Relaxed)) * win[i])
            .collect();
        let norm = 2.0 / win.iter().sum::<f32>();
        let bin = self.rate as f32 / n as f32;
        (0..count)
            .map(|b| {
                let f0 = low * (high / low).powf(b as f32 / count as f32);
                let f1 = low * (high / low).powf((b + 1) as f32 / count as f32);
                let (k0, k1) = ((f0 / bin).round() as usize, ((f1 / bin).round() as usize).max((f0 / bin).round() as usize + 1));
                (k0..k1.min(n / 2)).map(|k| goertzel(&x, k, n) * norm).fold(0.0, f32::max)
            })
            .collect()
    }
}

fn goertzel(x: &[f32], k: usize, n: usize) -> f32 {
    let w = std::f32::consts::TAU * k as f32 / n as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt()
}

/// Left and right gains for a sound at `source` heard from `listener`, whose right-hand direction is `right`
/// (REQ-AMB-005, ADR-0011): constant-power pan by the side (-3 dB each side when straight ahead), times a
/// linear distance fade from 1 at `near` to 0 at `far` (no fade without `far`).
pub fn positional(source: [f32; 3], listener: [f32; 3], right: [f32; 3], near: f32, far: Option<f32>) -> [f32; 2] {
    let d = [source[0] - listener[0], source[1] - listener[1], source[2] - listener[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let rlen = (right[0] * right[0] + right[1] * right[1] + right[2] * right[2]).sqrt();
    let side = if dist > 1e-6 && rlen > 1e-6 { ((d[0] * right[0] + d[1] * right[1] + d[2] * right[2]) / (dist * rlen)).clamp(-1.0, 1.0) } else { 0.0 };
    let fade = match far {
        Some(far) => (1.0 - (dist - near) / (far - near)).clamp(0.0, 1.0),
        None => 1.0,
    };
    let [l, r] = pan(side);
    [l * fade, r * fade]
}

/// Constant-power pan: -1 is left, 0 the middle (-3 dB each side), 1 right.
pub fn pan(side: f32) -> [f32; 2] {
    let angle = (side.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [angle.cos(), angle.sin()]
}

/// Echo: `time` back, fed back into itself. The buffer holds up to `MAX_DELAY_SECS`.
pub struct Delay {
    buf: Vec<f32>,
    pos: usize,
    rate: f32,
    frames: usize,
    pub feedback: f32,
    pub wet: f32,
    pub dry: f32,
}

pub const MAX_DELAY_SECS: f32 = 4.0;

impl Delay {
    pub fn new(rate: u32, time_ms: f32, feedback: f32, wet: f32, dry: f32) -> Delay {
        let len = (MAX_DELAY_SECS * rate as f32) as usize + 1;
        let mut d = Delay { buf: vec![0.0; len * 2], pos: 0, rate: rate as f32, frames: 1, feedback, wet, dry };
        d.set_time(time_ms);
        d
    }

    pub fn set_time(&mut self, ms: f32) {
        // shortcut: a new time jumps (a click if it moves while echoing); glide it if delay sweeps are wanted.
        self.frames = ((ms / 1000.0 * self.rate).round() as usize).clamp(1, self.buf.len() / 2 - 1);
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        let len = self.buf.len() / 2;
        for fr in buf.as_chunks_mut::<2>().0 {
            let r = (self.pos + len - self.frames) % len;
            for c in 0..2 {
                let d = self.buf[r * 2 + c];
                self.buf[self.pos * 2 + c] = fr[c] + d * self.feedback;
                fr[c] = fr[c] * self.dry + d * self.wet;
            }
            self.pos = (self.pos + 1) % len;
        }
    }
}

/// Soft clipping (tanh), mixed with the dry signal.
pub struct Distortion {
    drive: f32,
    pub mix: f32,
}

impl Distortion {
    pub fn new(drive_db: f32, mix: f32) -> Distortion {
        let mut d = Distortion { drive: 1.0, mix };
        d.set_drive(drive_db);
        d
    }

    pub fn set_drive(&mut self, db: f32) {
        self.drive = db_to_lin(db.max(0.0));
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        let norm = self.drive.tanh();
        for x in buf {
            let y = (*x * self.drive).tanh() / norm;
            *x += (y - *x) * self.mix;
        }
    }
}

/// Fewer bits and a lower sample rate (sample and hold), mixed with the dry signal.
pub struct Bitcrush {
    rate: f32,
    step: f32,
    hold: f32,
    count: f32,
    held: [f32; 2],
    pub mix: f32,
}

impl Bitcrush {
    pub fn new(rate: u32, bits: f32, rate_hz: f32, mix: f32) -> Bitcrush {
        let mut b = Bitcrush { rate: rate as f32, step: 0.0, hold: 1.0, count: 0.0, held: [0.0; 2], mix };
        b.set_bits(bits);
        b.set_rate(rate_hz);
        b
    }

    pub fn set_bits(&mut self, bits: f32) {
        self.step = 2.0 / 2f32.powf(bits.clamp(1.0, 24.0));
    }

    pub fn set_rate(&mut self, hz: f32) {
        self.hold = (self.rate / hz.clamp(1.0, self.rate)).max(1.0);
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for fr in buf.as_chunks_mut::<2>().0 {
            if self.count <= 0.0 {
                self.count += self.hold;
                for c in 0..2 {
                    self.held[c] = (fr[c] / self.step).round() * self.step;
                }
            }
            self.count -= 1.0;
            for c in 0..2 {
                fr[c] += (self.held[c] - fr[c]) * self.mix;
            }
        }
    }
}

/// A short delay swept by a sine: chorus (about 15 ms, no feedback) or flanger (about 1 ms, with feedback).
/// The right channel's sweep runs a quarter turn behind the left's.
pub struct Modulation {
    buf: Vec<f32>,
    pos: usize,
    rate: f32,
    phase: f32,
    base_ms: f32,
    pub rate_hz: f32,
    pub depth_ms: f32,
    pub feedback: f32,
    pub mix: f32,
}

impl Modulation {
    pub fn chorus(rate: u32, rate_hz: f32, depth_ms: f32, mix: f32) -> Modulation {
        Modulation::new(rate, 15.0, rate_hz, depth_ms, 0.0, mix)
    }

    pub fn flanger(rate: u32, rate_hz: f32, depth_ms: f32, feedback: f32, mix: f32) -> Modulation {
        Modulation::new(rate, 1.0, rate_hz, depth_ms, feedback, mix)
    }

    fn new(rate: u32, base_ms: f32, rate_hz: f32, depth_ms: f32, feedback: f32, mix: f32) -> Modulation {
        // Room for the base delay plus the deepest sweep allowed (`MAX_DEPTH_MS`).
        let len = ((base_ms + MAX_DEPTH_MS) / 1000.0 * rate as f32) as usize + 4;
        Modulation { buf: vec![0.0; len * 2], pos: 0, rate: rate as f32, phase: 0.0, base_ms, rate_hz, depth_ms, feedback, mix }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        let len = self.buf.len() / 2;
        let step = std::f32::consts::TAU * self.rate_hz / self.rate;
        let depth = self.depth_ms.clamp(0.0, MAX_DEPTH_MS);
        for fr in buf.as_chunks_mut::<2>().0 {
            for c in 0..2 {
                let lfo = 0.5 + 0.5 * (self.phase - c as f32 * std::f32::consts::FRAC_PI_2).sin();
                let back = (self.base_ms + depth * lfo) / 1000.0 * self.rate;
                let t = self.pos as f32 + len as f32 - back;
                let k = t as usize;
                let x = t - k as f32;
                let (a, b) = (self.buf[(k % len) * 2 + c], self.buf[((k + 1) % len) * 2 + c]);
                let d = a + (b - a) * x;
                self.buf[self.pos * 2 + c] = fr[c] + d * self.feedback;
                fr[c] += (d - fr[c]) * self.mix;
            }
            self.pos = (self.pos + 1) % len;
            self.phase = (self.phase + step) % std::f32::consts::TAU;
        }
    }
}

pub const MAX_DEPTH_MS: f32 = 20.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, rate: u32, frames: usize, amp: f32) -> Vec<f32> {
        (0..frames).flat_map(|i| {
            let v = amp * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin();
            [v, v]
        }).collect()
    }

    /// Level of a 0.5 sine at `hz` after `fx`, in dB, once settled.
    fn gain_at(hz: f32, mut fx: impl FnMut(&mut [f32])) -> f32 {
        let rate = 48000.0;
        let mut buf: Vec<f32> = (0..48000).flat_map(|i| [0.5 * (std::f32::consts::TAU * hz * i as f32 / rate).sin(); 2]).collect();
        fx(&mut buf);
        let peak = buf[24000 * 2..].iter().fold(0f32, |m, v| m.max(v.abs()));
        20.0 * (peak / 0.5).log10()
    }

    #[test]
    fn filters_shape_their_bands() {
        let f = |kind, freq, gain| move |b: &mut [f32]| Filter::new(48000, kind, freq, gain, std::f32::consts::FRAC_1_SQRT_2).process(b);
        assert!(gain_at(50.0, f(FilterKind::Highpass, 1000.0, 0.0)) < -30.0);
        assert!(gain_at(10000.0, f(FilterKind::Highpass, 1000.0, 0.0)).abs() < 0.2);
        assert!((gain_at(1000.0, f(FilterKind::Peak, 1000.0, 6.0)) - 6.0).abs() < 0.2);
        assert!((gain_at(50.0, f(FilterKind::LowShelf, 300.0, -6.0)) + 6.0).abs() < 0.3);
        assert!(gain_at(10000.0, f(FilterKind::LowShelf, 300.0, -6.0)).abs() < 0.3);
        assert!((gain_at(15000.0, f(FilterKind::HighShelf, 3000.0, 4.0)) - 4.0).abs() < 0.3);
    }

    #[test]
    fn delay_echoes_after_its_time() {
        let mut d = Delay::new(1000, 10.0, 0.5, 1.0, 0.0);
        let mut buf = vec![0.0; 40 * 2];
        buf[0] = 1.0;
        d.process(&mut buf);
        let left: Vec<f32> = buf.iter().step_by(2).copied().collect();
        assert_eq!((left[10], left[20], left[30]), (1.0, 0.5, 0.25));
        assert_eq!(left.iter().filter(|v| **v != 0.0).count(), 3);
    }

    #[test]
    fn distortion_and_bitcrush_stay_in_range() {
        let mut buf: Vec<f32> = (0..2000).map(|i| (i as f32 * 0.01).sin()).collect();
        Distortion::new(24.0, 1.0).process(&mut buf);
        assert!(buf.iter().all(|v| v.abs() <= 1.0 + 1e-6));
        let mut buf: Vec<f32> = (0..2000).map(|i| (i as f32 * 0.01).sin() * 0.9).collect();
        Bitcrush::new(48000, 2.0, 48000.0, 1.0).process(&mut buf);
        // 2 bits: steps of 0.5.
        assert!(buf.iter().all(|v| (v * 2.0).fract() == 0.0), "{:?}", &buf[..8]);
    }

    #[test]
    fn chorus_and_flanger_are_stable_and_pass_dc() {
        for mut m in [Modulation::chorus(48000, 1.0, 20.0, 0.5), Modulation::flanger(48000, 0.5, 20.0, 0.95, 0.5)] {
            let mut buf = vec![0.25; 48000 * 2];
            m.process(&mut buf);
            assert!(buf.iter().all(|v| v.is_finite() && v.abs() < 10.0));
            assert!(buf[40000 * 2] > 0.2, "{}", buf[40000 * 2]);
        }
    }

    #[test]
    fn lowpass_glides_to_a_new_cutoff() {
        let mut lp = Filter::lowpass(48000, 8000.0);
        lp.process(&mut [0.0; 2]);
        lp.glide_to(400.0);
        let mut buf = vec![0.0; 2 * 480];
        lp.process(&mut buf);
        // 10 ms in (half a time constant): on the way, not there.
        assert!(lp.cutoff < 8000.0 && lp.cutoff > 1000.0, "{}", lp.cutoff);
        for _ in 0..30 {
            lp.process(&mut buf);
        }
        assert_eq!(lp.cutoff, 400.0);
    }

    #[test]
    fn limiter_holds_the_ceiling() {
        let mut l = Limiter::new(48000, -6.0);
        let mut buf = sine(440.0, 48000, 4800, 1.5);
        l.process(&mut buf);
        let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= db_to_lin(-6.0) + 1e-6, "{peak}");
    }

    #[test]
    fn spectrum_finds_the_tone() {
        let tap = SpectrumTap::new(48000);
        tap.push(&sine(1000.0, 48000, 4096, 0.5));
        let bands = tap.bands(8, 60.0, 16000.0);
        let loudest = bands.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        // Band 4 covers 60 * (16000/60)^(4/8) = 980 Hz up to 2008 Hz.
        assert_eq!(loudest, 4, "{bands:?}");
        assert!((bands[4] - 0.5).abs() < 0.1, "{bands:?}");
    }

    #[test]
    fn lowpass_cuts_highs() {
        let mut lp = Filter::lowpass(48000, 500.0);
        let mut buf = sine(8000.0, 48000, 4800, 1.0);
        lp.process(&mut buf);
        let peak = buf[4000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 0.01, "{peak}");
    }

    #[test]
    fn reverb_rings_after_the_input() {
        let mut r = Reverb::new(48000, 0.8, 0.3, 0.5, 1.0);
        let mut buf = vec![0.0; 48000 * 2];
        buf[0] = 1.0;
        buf[1] = 1.0;
        r.process(&mut buf);
        let tail = buf[24000..26000].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail > 1e-4, "{tail}");
    }

    #[test]
    fn positional_pans_by_side_and_fades_by_distance() {
        let (o, r) = ([0.0; 3], [1.0, 0.0, 0.0]);
        let g = |src: [f32; 3]| positional(src, o, r, 1.0, Some(11.0));
        let [l, rr] = g([0.0, 0.0, 1.0]);
        assert!((l - rr).abs() < 1e-6 && (l - 0.5f32.sqrt()).abs() < 1e-6, "ahead: equal, -3 dB");
        let [l, rr] = g([1.0, 0.0, 0.0]);
        assert!(l.abs() < 1e-6 && (rr - 1.0).abs() < 1e-6, "right side: right only");
        let [l, rr] = g([-1.0, 0.0, 0.0]);
        assert!((l - 1.0).abs() < 1e-6 && rr.abs() < 1e-6, "left side: left only");
        assert!((g([-6.0, 0.0, 0.0])[0] - 0.5).abs() < 1e-6, "halfway from near to far: half");
        assert_eq!(g([-20.0, 0.0, 0.0]), [0.0, 0.0], "past far: silent");
        assert!((positional([-50.0, 0.0, 0.0], o, r, 1.0, None)[0] - 1.0).abs() < 1e-6, "no far: no fade");
    }
}
