//! REQ-AMB-001–004 (ADR-0011): beds loop without a seam, scatters stay in their ranges and replay from a seed,
//! states crossfade, and snapped scatters start on the beat.

use std::path::Path;

use cuewerk::clip::Library;
use cuewerk::engine::{self, EventKind};
use cuewerk::offline::{self, parse_ops};

const RATE: u32 = 8000;

fn render(d: &Path, kdl: &str, cue: &str, ops: &str, secs: f64) -> offline::Render {
    std::fs::write(d.join("p.kdl"), kdl).unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &d.join("p.kdl")).unwrap();
    offline::render(&lib, &pr, pr.cue(cue).unwrap(), &parse_ops(ops).unwrap(), secs).unwrap()
}

/// Frames where the left channel turns on after silence.
fn onsets(audio: &[f32]) -> Vec<usize> {
    let left: Vec<f32> = audio.iter().step_by(2).copied().collect();
    (0..left.len()).filter(|&i| left[i] != 0.0 && (i == 0 || left[i - 1] == 0.0)).collect()
}

#[test]
fn beds_loop_without_a_seam() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let len = 1000;
    let bed: Vec<f32> = (0..len).flat_map(|i| [i as f32 / len as f32, -(i as f32) / len as f32]).collect();
    offline::write_wav(&d.join("bed.wav"), RATE, &bed).unwrap();
    let r = render(d, "cuewerk 1\nambience \"room\" { bed \"air\" \"bed.wav\" }\n", "room", "", 1.0);
    assert_eq!(r.audio.len(), RATE as usize * 2);
    for (i, s) in r.audio.iter().enumerate() {
        assert_eq!(*s, bed[i % (len * 2)], "sample {i}");
    }
    // An ambience sends no section, beat or bar events.
    assert!(r.events.is_empty(), "{:?}", r.events.len());
}

const SCATTER: &str = r#"cuewerk 1
ambience "field" seed=SEED {
    scatter "birds" {
        file "dc.wav"
        interval 0.5 1.5
        gain -12 -3
    }
}
"#;

#[test]
fn scatters_stay_in_range_and_replay_from_a_seed() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    offline::write_wav(&d.join("dc.wav"), RATE, &vec![0.5; 400 * 2]).unwrap();
    let r = render(d, &SCATTER.replace("SEED", "7"), "field", "", 60.0);
    let on = onsets(&r.audio);
    assert!(on.len() > 30, "{} hits in 60 s", on.len());
    for w in on.windows(2) {
        let gap = (w[1] - w[0]) as f64 / RATE as f64;
        assert!((0.5..=1.5).contains(&gap), "interval {gap}");
    }
    for &i in &on {
        // DC 0.5, centre pan (-3 dB each side), then the drawn gain.
        let db = 20.0 * (r.audio[i * 2] / (0.5 * std::f32::consts::FRAC_1_SQRT_2)).log10();
        assert!((-12.0 - 1e-3..=-3.0 + 1e-3).contains(&db), "gain {db} dB");
    }
    let again = render(d, &SCATTER.replace("SEED", "7"), "field", "", 60.0);
    assert!(again.audio == r.audio, "the same seed renders the same");
    let other = render(d, &SCATTER.replace("SEED", "8"), "field", "", 60.0);
    assert!(other.audio != r.audio, "another seed renders differently");
}

#[test]
fn states_crossfade_over_their_length() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    offline::write_wav(&d.join("a.wav"), RATE, &[0.2, 0.0].repeat(500)).unwrap();
    offline::write_wav(&d.join("b.wav"), RATE, &[0.0, 0.4].repeat(700)).unwrap();
    let kdl = r#"cuewerk 1
ambience "field" state="day" {
    bed "day" "a.wav"
    bed "rain" "b.wav"
    state "day" play="day"
    state "rain" play="rain" fade=2
}
"#;
    let r = render(d, kdl, "field", "1 state rain", 4.0);
    let at = |secs: f64| {
        let i = (secs * RATE as f64) as usize * 2;
        (r.audio[i], r.audio[i + 1])
    };
    assert_eq!(at(0.5), (0.2, 0.0), "only the start state plays");
    let (l, rr) = at(2.0);
    assert!((l - 0.1).abs() < 1e-3 && (rr - 0.2).abs() < 1e-3, "halfway: {l} {rr}");
    assert_eq!(at(3.5), (0.0, 0.4), "after the fade");
}

#[test]
fn snapped_scatters_start_on_the_beat() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    offline::write_wav(&d.join("dc.wav"), RATE, &vec![0.5; 100 * 2]).unwrap();
    offline::write_wav(&d.join("loop.wav"), RATE, &vec![0.0; 16000 * 2]).unwrap();
    let kdl = r#"cuewerk 1
cue "town" bpm=120 seed=3 {
    section "a" next="a" { part "x" "loop.wav" }
    scatter "bells" at="beat" { file "dc.wav"; interval 0.3 0.7 }
}
"#;
    let r = render(d, kdl, "town", "", 20.0);
    let on = onsets(&r.audio);
    assert!(on.len() > 10, "{} hits", on.len());
    // 120 BPM at 8 kHz: a beat every 4000 frames.
    assert!(on.iter().all(|i| i % 4000 == 0), "{on:?}");
    assert!(r.events.iter().any(|e| matches!(e.kind, EventKind::Beat(_))));
}
