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

/// RBJ low-pass, stereo.
pub struct Lowpass {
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

impl Lowpass {
    pub fn new(rate: u32, cutoff: f32) -> Lowpass {
        let glide = 1.0 - (-(GLIDE_STEP as f32) / (0.02 * rate as f32)).exp();
        let mut l = Lowpass { rate: rate as f32, b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z: [[0.0; 2]; 2], cutoff: 0.0, target: cutoff, glide, processed: false, to_step: 0 };
        l.set_cutoff(cutoff);
        l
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
        let alpha = w.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos) / a0;
        self.b = [b1 / 2.0, b1, b1 / 2.0];
        self.a = [-2.0 * cos / a0, (1.0 - alpha) / a0];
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, rate: u32, frames: usize, amp: f32) -> Vec<f32> {
        (0..frames).flat_map(|i| {
            let v = amp * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin();
            [v, v]
        }).collect()
    }

    #[test]
    fn lowpass_glides_to_a_new_cutoff() {
        let mut lp = Lowpass::new(48000, 8000.0);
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
        let mut lp = Lowpass::new(48000, 500.0);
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
