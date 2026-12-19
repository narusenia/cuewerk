//! Mixer time and heard time on the game thread (REQ-CORE-002, REQ-CORE-007, ADR-0009).
//!
//! The engine stamps each render call with the frames it covers and the moment it ran. Between calls the
//! game interpolates from the OS monotonic clock, never past what has been rendered and never backwards.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::time::Instant;

/// Written by the audio thread, read by the game thread (a sequence lock over three numbers).
pub struct Stamp {
    seq: AtomicU64,
    start: AtomicU64,
    end: AtomicU64,
    nanos: AtomicU64,
    epoch: Instant,
}

impl Stamp {
    pub(crate) fn new() -> Stamp {
        Stamp {
            seq: AtomicU64::new(0),
            start: AtomicU64::new(0),
            end: AtomicU64::new(0),
            nanos: AtomicU64::new(0),
            epoch: Instant::now(),
        }
    }

    pub(crate) fn store(&self, start: u64, end: u64, at: Instant) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        self.start.store(start, Ordering::Relaxed);
        self.end.store(end, Ordering::Relaxed);
        self.nanos.store(at.saturating_duration_since(self.epoch).as_nanos() as u64, Ordering::Relaxed);
        self.seq.store(s + 2, Ordering::Release);
    }

    /// (first frame of the last render, frame after it, when it ran); `None` before the first render.
    fn load(&self) -> Option<(u64, u64, Instant)> {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 {
                return None;
            }
            let v = (
                self.start.load(Ordering::Relaxed),
                self.end.load(Ordering::Relaxed),
                self.nanos.load(Ordering::Relaxed),
            );
            fence(Ordering::Acquire);
            if s1.is_multiple_of(2) && self.seq.load(Ordering::Relaxed) == s1 {
                return Some((v.0, v.1, self.epoch + std::time::Duration::from_nanos(v.2)));
            }
        }
    }
}

pub struct Clock {
    rate: u32,
    stamp: Arc<Stamp>,
    /// Output latency in seconds, from the engine or device the audio goes to.
    pub output_latency: f64,
    /// The player's calibration offset in seconds (REQ-RHYTHM-003 in rhythema). Positive means notes come later.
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

    /// Seconds of audio the mixer has reached at `now`: the last render's start plus the time since it ran,
    /// capped at what was rendered, and never less than an earlier answer.
    pub fn mixer_time_at(&mut self, now: Instant) -> f64 {
        let Some((start, end, at)) = self.stamp.load() else { return self.last };
        let r = self.rate as f64;
        let t = (start as f64 / r + now.saturating_duration_since(at).as_secs_f64()).min(end as f64 / r);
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

/// Offset (seconds) that cancels the median tap error against a click on every beat, as rhythema's
/// `BeatClock.calibration_offset`: taps are in beats; the upper median is taken for an even count.
pub fn calibration_offset(tap_beats: &[f64], click_bpm: f64) -> f64 {
    let mut errors: Vec<f64> = tap_beats.iter().map(|b| (b - b.round()) * 60.0 / click_bpm).collect();
    errors.sort_by(f64::total_cmp);
    errors[errors.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn interpolated_time_never_goes_back_under_jitter() {
        let stamp = Arc::new(Stamp::new());
        let mut clock = Clock::new(48000, Arc::clone(&stamp));
        let t0 = Instant::now();
        let mut frame = 0u64;
        let mut wall = Duration::ZERO;
        let mut prev = f64::MIN;
        // 512-frame callbacks (10.67 ms) arriving early and late by up to 4 ms; the game asks every 1 ms.
        for i in 0..2000u64 {
            let jitter = Duration::from_micros((i * 7919) % 8000);
            stamp.store(frame, frame + 512, t0 + wall + jitter);
            for q in 0..11 {
                let t = clock.mixer_time_at(t0 + wall + Duration::from_millis(q));
                assert!(t >= prev, "went back from {prev} to {t} at callback {i}");
                prev = t;
            }
            frame += 512;
            wall += Duration::from_micros(10_667);
        }
        assert!((prev - frame as f64 / 48000.0).abs() < 0.02);
    }

    #[test]
    fn heard_time_subtracts_latency_and_offset() {
        let stamp = Arc::new(Stamp::new());
        let mut clock = Clock::new(1000, Arc::clone(&stamp));
        let t0 = Instant::now();
        stamp.store(1000, 1100, t0);
        clock.output_latency = 0.05;
        clock.offset = 0.01;
        assert!((clock.heard_time_at(t0 + Duration::from_millis(20)) - 0.96).abs() < 1e-9);
        clock.anchor(7, 500, 0);
        assert!((clock.song_time_at(7, t0 + Duration::from_millis(20)).unwrap() - 0.46).abs() < 1e-9);
    }

    #[test]
    fn calibration_matches_rhythema() {
        // Taps 20 ms, 30 ms and 10 ms late and one 40 ms early at 120 BPM (0.5 s a beat): the upper median is 20 ms.
        let taps = [1.04, 2.06, 3.02, 3.92];
        assert!((calibration_offset(&taps, 120.0) - 0.02).abs() < 1e-9);
    }
}
