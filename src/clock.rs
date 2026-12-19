//! Mixer time and heard time on the game thread (REQ-CORE-002, REQ-CORE-007, ADR-0009).
//!
//! The audio thread renders ahead of what is heard, by an amount that wobbles with each callback, and some drivers
//! (Unity on Android, Godot's dummy driver) render several blocks at once and then wait. So the engine tracks the
//! *lead*: how far the OS clock is past the frames it starts rendering, at its latest-timed renders (the first of
//! a burst). The game reads mixer time as the OS clock minus that lead: smooth whatever the callback pattern,
//! never past what has been rendered and never backwards.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering, fence};
use std::time::Instant;

/// Written by the audio thread, read by the game thread (a sequence lock over two numbers).
pub struct Stamp {
    seq: AtomicU64,
    end: AtomicU64,
    lead: AtomicI64,
    epoch: Instant,
}

impl Stamp {
    pub(crate) fn new() -> Stamp {
        Stamp { seq: AtomicU64::new(0), end: AtomicU64::new(0), lead: AtomicI64::new(0), epoch: Instant::now() }
    }

    /// Nanoseconds from the stamp's epoch to `at`.
    pub(crate) fn nanos(&self, at: Instant) -> i64 {
        at.saturating_duration_since(self.epoch).as_nanos() as i64
    }

    /// `end`: the frame after the last one rendered; `lead`: from `Lead::update`.
    pub(crate) fn store(&self, end: u64, lead: i64) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        self.end.store(end, Ordering::Relaxed);
        self.lead.store(lead, Ordering::Relaxed);
        self.seq.store(s + 2, Ordering::Release);
    }

    /// (frame after the last render, lead in ns); `None` before the first render.
    fn load(&self) -> Option<(u64, i64)> {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 {
                return None;
            }
            let v = (self.end.load(Ordering::Relaxed), self.lead.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if s1.is_multiple_of(2) && self.seq.load(Ordering::Relaxed) == s1 {
                return Some(v);
            }
        }
    }
}

/// Audio-thread estimate of the lead (ns of OS clock minus ns of audio at a render's first frame). Each 0.25 s
/// block keeps its largest lead, the latest-timed render; the estimate is the lower median of the last 8 blocks
/// and the current one, so one render that ran late does not move it, and drift and glitches are followed within
/// about a second. No allocation.
pub(crate) struct Lead {
    rate: u64,
    block_start: i64,
    block_max: i64,
    maxima: [i64; 8],
    count: usize,
    next: usize,
}

impl Lead {
    const BLOCK_NS: i64 = 250_000_000;

    pub(crate) fn new(rate: u32) -> Lead {
        Lead { rate: rate as u64, block_start: i64::MIN, block_max: i64::MIN, maxima: [0; 8], count: 0, next: 0 }
    }

    /// A render of frames from `start` ran at `at_ns`; returns the lead to stamp.
    pub(crate) fn update(&mut self, start: u64, at_ns: i64) -> i64 {
        let lead = at_ns - (start as u128 * 1_000_000_000 / self.rate as u128) as i64;
        if self.block_start == i64::MIN {
            self.block_start = at_ns;
        }
        if at_ns - self.block_start >= Self::BLOCK_NS && self.block_max != i64::MIN {
            self.maxima[self.next] = self.block_max;
            self.next = (self.next + 1) % self.maxima.len();
            self.count = (self.count + 1).min(self.maxima.len());
            self.block_start = at_ns;
            self.block_max = i64::MIN;
        }
        self.block_max = self.block_max.max(lead);
        let mut v = [0i64; 9];
        v[..self.count].copy_from_slice(&self.maxima[..self.count]);
        v[self.count] = self.block_max;
        let v = &mut v[..=self.count];
        v.sort_unstable();
        // The lower median: a burst at startup or a render that ran late only ever raises a block's maximum.
        v[(v.len() - 1) / 2]
    }
}

pub struct Clock {
    rate: u32,
    stamp: Arc<Stamp>,
    /// Output latency in seconds, from the engine or device the audio goes to.
    pub output_latency: f64,
    /// The player's calibration offset in seconds. Positive means notes come later.
    pub offset: f64,
    last: f64,
    anchors: HashMap<u32, (u64, u64)>,
}

impl Clock {
    pub(crate) fn new(rate: u32, stamp: Arc<Stamp>) -> Clock {
        Clock { rate, stamp, output_latency: 0.0, offset: 0.0, last: 0.0, anchors: HashMap::new() }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Seconds of audio the mixer has reached at `now`: the OS clock minus the render lead, capped at what was
    /// rendered, and never less than an earlier answer.
    pub fn mixer_time_at(&mut self, now: Instant) -> f64 {
        let Some((end, lead)) = self.stamp.load() else { return self.last };
        let t = ((self.stamp.nanos(now) - lead) as f64 / 1e9).min(end as f64 / self.rate as f64);
        self.last = self.last.max(t);
        self.last
    }

    pub fn mixer_time(&mut self) -> f64 {
        self.mixer_time_at(Instant::now())
    }

    /// Seconds of audio the player is hearing at `now`.
    pub fn heard_time_at(&mut self, now: Instant) -> f64 {
        self.mixer_time_at(now) - self.output_latency - self.offset
    }

    pub fn heard_time(&mut self) -> f64 {
        self.heard_time_at(Instant::now())
    }

    /// When an engine frame (an event's `frame`) is heard, on the `heard_time` scale.
    pub fn heard_time_of(&self, frame: u64) -> f64 {
        frame as f64 / self.rate as f64
    }

    /// Song seconds of a player as heard at `now`, from the last event it sent. `None` before its first event.
    pub fn song_time_at(&mut self, player: u32, now: Instant) -> Option<f64> {
        let (frame, song) = *self.anchors.get(&player)?;
        Some(self.heard_time_at(now) - frame as f64 / self.rate as f64 + song as f64 / self.rate as f64)
    }

    pub(crate) fn anchor(&mut self, player: u32, frame: u64, song: u64) {
        self.anchors.insert(player, (frame, song));
    }
}

/// Offset (seconds) that cancels the median tap error against a click on every beat.
/// Taps are in beats; the upper median is taken for an even count.
pub fn calibration_offset(tap_beats: &[f64], click_bpm: f64) -> f64 {
    let mut errors: Vec<f64> = tap_beats.iter().map(|b| (b - b.round()) * 60.0 / click_bpm).collect();
    errors.sort_by(f64::total_cmp);
    errors[errors.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Renders frames `start..end` at `at`, as the engine does.
    fn render(stamp: &Stamp, lead: &mut Lead, start: u64, end: u64, at: Instant) {
        stamp.store(end, lead.update(start, stamp.nanos(at)));
    }

    /// Residuals (s) of (wall, clock) pairs around their least-squares line.
    fn residuals(s: &[(f64, f64)]) -> Vec<f64> {
        let n = s.len() as f64;
        let (mx, my) = s.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
        let (sxy, sxx) = s.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + (x - mx) * (y - my), b + (x - mx) * (x - mx)));
        s.iter().map(|(x, y)| y - (my + sxy / sxx * (x - mx))).collect()
    }

    #[test]
    fn interpolated_time_never_goes_back_under_jitter() {
        let stamp = Arc::new(Stamp::new());
        let mut lead = Lead::new(48000);
        let mut clock = Clock::new(48000, Arc::clone(&stamp));
        let t0 = stamp.epoch + Duration::from_millis(1);
        let mut frame = 0u64;
        let mut wall = Duration::ZERO;
        let mut prev = f64::MIN;
        let mut reads = vec![];
        // 512-frame callbacks (10.67 ms) arriving early and late by up to 4 ms; the game asks every 1 ms.
        for i in 0..2000u64 {
            let jitter = Duration::from_micros((i * 7919) % 8000);
            render(&stamp, &mut lead, frame, frame + 512, t0 + wall + jitter);
            for q in 0..11 {
                let now = t0 + wall + Duration::from_millis(q);
                let t = clock.mixer_time_at(now);
                assert!(t >= prev, "went back from {prev} to {t} at callback {i}");
                prev = t;
                if i > 300 {
                    reads.push((now.duration_since(t0).as_secs_f64(), t));
                }
            }
            frame += 512;
            wall += Duration::from_micros(10_667);
        }
        assert!((prev - frame as f64 / 48000.0).abs() < 0.02);
        let worst = residuals(&reads).iter().fold(0f64, |m, e| m.max(e.abs()));
        assert!(worst < 0.002, "clock error up to {:.2} ms", worst * 1000.0);
    }

    /// A driver that renders four 256-frame blocks at once every 21.3 ms (as Unity on Android does), with one
    /// render running 10 ms late: the clock still follows real time within 1 ms.
    #[test]
    fn bursts_give_a_smooth_clock() {
        let stamp = Arc::new(Stamp::new());
        let mut lead = Lead::new(48000);
        let mut clock = Clock::new(48000, Arc::clone(&stamp));
        let t0 = stamp.epoch + Duration::from_millis(1);
        let (mut frame, mut reads) = (0u64, vec![]);
        for burst in 0..400u64 {
            let at = t0 + Duration::from_micros(burst * 21_333 + (burst * 2477) % 600);
            let at = if burst == 200 { at + Duration::from_millis(10) } else { at };
            for _ in 0..4 {
                render(&stamp, &mut lead, frame, frame + 256, at);
                frame += 256;
            }
            for q in 0..21 {
                let now = t0 + Duration::from_micros(burst * 21_333 + q * 1000);
                let t = clock.mixer_time_at(now);
                if burst > 50 {
                    reads.push((now.duration_since(t0).as_secs_f64(), t));
                }
            }
        }
        let worst = residuals(&reads).iter().fold(0f64, |m, e| m.max(e.abs()));
        assert!(worst < 0.001, "clock error up to {:.2} ms", worst * 1000.0);
    }

    #[test]
    fn heard_time_subtracts_latency_and_offset() {
        let stamp = Arc::new(Stamp::new());
        let mut lead = Lead::new(1000);
        let mut clock = Clock::new(1000, Arc::clone(&stamp));
        let t0 = stamp.epoch + Duration::from_secs(2);
        render(&stamp, &mut lead, 1000, 1100, t0);
        clock.output_latency = 0.05;
        clock.offset = 0.01;
        assert!((clock.heard_time_at(t0 + Duration::from_millis(20)) - 0.96).abs() < 1e-9);
        clock.anchor(7, 500, 0);
        assert!((clock.song_time_at(7, t0 + Duration::from_millis(20)).unwrap() - 0.46).abs() < 1e-9);
    }

    #[test]
    fn calibration_takes_the_upper_median() {
        // Taps 20 ms, 30 ms and 10 ms late and one 40 ms early at 120 BPM (0.5 s a beat): the upper median is 20 ms.
        let taps = [1.04, 2.06, 3.02, 3.92];
        assert!((calibration_offset(&taps, 120.0) - 0.02).abs() < 1e-9);
    }
}
