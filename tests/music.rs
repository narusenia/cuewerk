//! Acceptance tests for v0.1: offline renders checked to the sample.
//! Parts are constant (DC) signals with distinct levels, so the level at each frame says what is playing.

use std::path::Path;
use std::sync::Arc;

use cuewerk::clip::Library;
use cuewerk::engine::{self, EventKind, LoadedCue, LoadedProject};
use cuewerk::offline::{self, parse_ops};

const RATE: u32 = 8000;
/// 120 BPM at 8 kHz: 4000 frames a beat, 16000 a bar.
const BEAT: usize = 4000;
const BAR: usize = 16000;

fn wav(dir: &Path, name: &str, frames: usize, level: f32) {
    offline::write_wav(&dir.join(name), RATE, &vec![level; frames * 2]).unwrap();
}

struct Fixture {
    _dir: tempfile::TempDir,
    lib: Library,
    project: Arc<LoadedProject>,
    cue: Arc<LoadedCue>,
}

/// intro (1 bar, 0.1) → loop (`loop_bars`, drums 0.2 + bass 0.4) → loop ...; outro (1 bar, 0.8) on request.
fn fixture(loop_bars: usize, extra: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "intro.wav", BAR, 0.1);
    wav(d, "drums.wav", BAR * loop_bars, 0.2);
    wav(d, "bass.wav", BAR * loop_bars, 0.4);
    wav(d, "outro.wav", BAR, 0.8);
    wav(d, "hit.wav", 100, 0.05);
    let kdl = format!(
        r#"cuewerk 1
cue "t" bpm=120 meter=4 {{
    section "intro" next="loop" {{ part "all" "intro.wav" }}
    section "loop" next="loop" {{
        part "drums" "drums.wav"
        part "bass" "bass.wav"
        marker "half" bar=1
    }}
    section "outro" {{ part "end" "outro.wav" }}
    stinger "hit" "hit.wav"
    {extra}
}}"#
    );
    std::fs::write(d.join("t.kdl"), kdl).unwrap();
    let lib = Library::new(RATE);
    let project = engine::load_project(&lib, &d.join("t.kdl")).unwrap();
    let cue = project.cues[0].clone();
    Fixture { _dir: dir, lib, project, cue }
}

fn render(f: &Fixture, ops: &str, secs: f64) -> offline::Render {
    offline::render(&f.lib, &f.project, &f.cue, &parse_ops(ops).unwrap(), secs).unwrap()
}

/// Left channel level at a frame.
fn at(r: &offline::Render, frame: usize) -> f32 {
    r.audio[frame * 2]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// REQ-MUSIC-002: intro → loop → loop → outro with no gap and no overlap, the outro starting at the first allowed bar.
#[test]
fn intro_loop_outro_is_gapless() {
    let f = fixture(2, "");
    let r = render(&f, "0 go_after outro 5", 60.0);
    // intro bar 0, loop bars 1-2 and 3-4, outro bar 5, then the cue ends.
    assert_eq!(r.audio.len(), 6 * BAR * 2);
    let expect = |frame: usize| match frame / BAR {
        0 => 0.1,
        1..=4 => 0.6,
        _ => 0.8,
    };
    for frame in 0..6 * BAR {
        assert!(close(at(&r, frame), expect(frame)), "frame {frame}: {}", at(&r, frame));
    }
    let scheduled: Vec<_> = r.events.iter().filter_map(|e| match e.kind {
        EventKind::Scheduled { section, bar } => Some((section, bar, e.song)),
        _ => None,
    }).collect();
    assert_eq!(scheduled, [(2, 5, 5 * BAR as u64)]);
}

/// REQ-MUSIC-001 / REQ-CORE-001: each timing switches on its exact frame.
#[test]
fn five_timings_land_on_their_frames() {
    // Asked 1.5 beats into the loop (frame 22000); the loop is 4 bars from frame 16000.
    for (timing, expect) in [("now", 22000), ("beat", 24000), ("bar", 32000), ("every:2", 48000), ("end", 80000)] {
        let f = fixture(4, "");
        let r = render(&f, &format!("2.75 go outro {timing}"), 30.0);
        assert!(close(at(&r, expect - 1), 0.6), "{timing}: before");
        assert!(close(at(&r, expect), 0.8), "{timing}: at {expect} got {}", at(&r, expect));
        assert_eq!(r.audio.len() / 2, expect + BAR, "{timing}: outro plays whole");
    }
}

/// REQ-MUSIC-001: a crossfade fades the old section out and the new one in over the given beats.
#[test]
fn crossfade_over_beats() {
    let f = fixture(4, "");
    let r = render(&f, "2.75 go outro bar fade=1", 30.0);
    assert!(close(at(&r, 32000), 0.6));
    assert!(close(at(&r, 32000 + BEAT / 2), 0.6 * 0.5 + 0.8 * 0.5));
    assert!(close(at(&r, 32000 + BEAT), 0.8));
}

/// REQ-CORE-002: beat, bar, section and marker events carry exact frames, also at a tempo with fractional beats.
#[test]
fn beat_events_are_exact() {
    let f = fixture(2, "");
    let r = render(&f, "0 go_after outro 3", 60.0);
    let beats: Vec<_> = r.events.iter().filter_map(|e| match e.kind {
        EventKind::Beat(b) => Some((b, e.frame)),
        _ => None,
    }).collect();
    assert_eq!(beats.len(), 16);
    for (i, (b, frame)) in beats.iter().enumerate() {
        assert_eq!((*b, *frame), (i as i64, (i * BEAT) as u64));
    }
    let markers: Vec<_> = r.events.iter().filter(|e| matches!(e.kind, EventKind::Marker { .. })).map(|e| e.frame).collect();
    assert_eq!(markers, [2 * BAR as u64]);

    // 184 BPM: 2608.695... frames a beat.
    let dir = tempfile::tempdir().unwrap();
    let spb = RATE as f64 * 60.0 / 184.0;
    let bar_len = (spb * 4.0 * 3.0).round() as usize;
    wav(dir.path(), "l.wav", bar_len, 0.5);
    std::fs::write(dir.path().join("f.kdl"), r#"cuewerk 1
cue "f" bpm=184 { section "l" next="l" { part "a" "l.wav" } }"#).unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &dir.path().join("f.kdl")).unwrap();
    let r = offline::render(&lib, &pr, &pr.cues[0], &[], 2.0 * bar_len as f64 / RATE as f64).unwrap();
    let beats: Vec<_> = r.events.iter().filter_map(|e| match e.kind {
        EventKind::Beat(b) => Some((b, e.frame)),
        _ => None,
    }).collect();
    assert_eq!(beats.len(), 24);
    for (b, frame) in beats {
        let (lap, k) = (b / 12, b % 12);
        assert_eq!(frame, lap as u64 * bar_len as u64 + (k as f64 * spb).round() as u64, "beat {b}");
    }
}

/// REQ-MUSIC-003: a state fades parts in and out from the next bar head.
#[test]
fn state_switches_parts_at_bar() {
    let f = fixture(4, r#"state "calm" parts="drums" fade=1
    state "full" parts="drums,bass""#);
    let r = render(&f, "2.75 state calm", 30.0);
    assert!(close(at(&r, 31999), 0.6));
    assert!(close(at(&r, 32000), 0.6));
    assert!(close(at(&r, 32000 + BEAT / 2), 0.4));
    assert!(close(at(&r, 32000 + BEAT), 0.2));
    let r = render(&f, "2.75 state calm\n4.5 state full", 30.0);
    assert!(close(at(&r, 47999), 0.2));
    assert!(close(at(&r, 48000), 0.6));
}

/// REQ-MUSIC-004: a parameter maps through its curve to a part's volume.
#[test]
fn param_curve_sets_volume() {
    let f = fixture(2, r#"param "danger" default=0 { volume "bass" 0 -80 1 0 }"#);
    let r = render(&f, "2.0 param danger 1\n3.0 param danger 0.5", 6.0);
    assert!(close(at(&r, BAR + 10), 0.6), "danger 1 brings the bass in: got {}", at(&r, BAR + 10));
    assert!(close(at(&r, 3 * RATE as usize - 1), 0.6));
    assert!(close(at(&r, 3 * RATE as usize), 0.2 + 0.4 * 0.01));
}

/// REQ-MUSIC-005: a stinger starts on the exact frame of the next beat.
#[test]
fn stinger_on_beat() {
    let f = fixture(2, "");
    let r = render(&f, "1.1 stinger hit beat", 4.0);
    assert!(close(at(&r, 3 * BEAT - 1), 0.1));
    assert!(close(at(&r, 3 * BEAT), 0.15));
    assert!(close(at(&r, 3 * BEAT + 99), 0.15));
    assert!(close(at(&r, 3 * BEAT + 100), 0.1));
}

/// REQ-MUSIC-006: duck, seek and at_bar called from code.
#[test]
fn direct_calls() {
    let f = fixture(2, "");
    let r = render(&f, "bar:1 duck 6 1 1 now", 4.0);
    let g = 10f32.powf(-6.0 / 20.0);
    assert!(close(at(&r, BAR - 1), 0.1));
    assert!(close(at(&r, BAR), 0.6 * g));
    assert!(close(at(&r, BAR + BEAT - 1), 0.6 * g));
    assert!(close(at(&r, BAR + 2 * BEAT), 0.6));

    // Skip the intro: song time jumps to bar 1 and beats count from 4.
    let r = render(&f, "0 seek 2.0", 2.0);
    assert!(close(at(&r, 0), 0.6));
    let first_beat = r.events.iter().find_map(|e| match e.kind {
        EventKind::Beat(b) => Some((b, e.frame, e.song)),
        _ => None,
    });
    assert_eq!(first_beat, Some((4, 0, BAR as u64)));

    // at_bar: due exactly at the bar head; a past bar is due at once.
    let (mut eng, mut ctl) = engine::new(RATE);
    let id = ctl.play(&f.cue).unwrap();
    ctl.at_bar(id, 2, 7).unwrap();
    let mut buf = vec![0.0; 1000 * 2];
    let mut due = vec![];
    for _ in 0..40 {
        eng.render(&mut buf);
        due.extend(ctl.poll().into_iter().filter(|e| matches!(e.kind, EventKind::Due(_))));
    }
    assert_eq!(due.iter().map(|e| (e.kind, e.frame)).collect::<Vec<_>>(), [(EventKind::Due(7), 2 * BAR as u64)]);
    ctl.at_bar(id, 1, 8).unwrap();
    eng.render(&mut buf);
    let late: Vec<_> = ctl.poll().into_iter().filter(|e| matches!(e.kind, EventKind::Due(_))).collect();
    assert_eq!(late.len(), 1);
    assert!(ctl.set_state(id, "nope").is_err(), "unknown names are errors (REQ-DATA-004)");
}

/// REQ-TOOL-001: the same inputs give the same audio.
#[test]
fn render_is_deterministic() {
    let f = fixture(2, r#"param "danger" default=0 { lowpass 0 8000 1 300 }"#);
    let ops = "1.0 param danger 0.7\nbar:2 stinger hit\n0 go_after outro 3";
    let a = render(&f, ops, 30.0);
    let b = render(&f, ops, 30.0);
    assert!(a.audio == b.audio && !a.audio.is_empty());
}

/// Done-when check for v0.1 on a real song: intro, loop and outro join sample for sample.
/// CUEWERK_SONG names a KDL file whose first cue has sections `intro`, `loop` and `outro` with one part each
/// and no params, gains or effects (so the render must equal the files);
/// CUEWERK_SONG_RATE is the files' sample rate (default 44100). Run with `cargo test --release -- --ignored`.
#[test]
#[ignore]
fn real_song_is_gapless() {
    let kdl = std::env::var("CUEWERK_SONG").expect("set CUEWERK_SONG");
    let rate = std::env::var("CUEWERK_SONG_RATE").map_or(44100, |r| r.parse().unwrap());
    let lib = Library::new(rate);
    let pr = engine::load_project(&lib, Path::new(&kdl)).unwrap();
    let cue = &pr.cues[0];
    let bars = |name: &str| {
        let s = cue.def.section(name).unwrap_or_else(|| panic!("no section {name}"));
        (cue.section_frames(s) as f64 / (cue.frames_per_beat() * cue.def.meter as f64)).round() as i64
    };
    // The loop plays twice, then the outro.
    let outro_bar = bars("intro") + 2 * bars("loop");
    let r = offline::render(&lib, &pr, cue, &parse_ops(&format!("0 go_after outro {outro_bar}")).unwrap(), 3600.0).unwrap();
    let mut expect = vec![];
    for name in ["intro", "loop", "loop", "outro"] {
        let mut l = Library::new(rate);
        l.stream_over_secs = f64::MAX;
        let file = &cue.def.sections[cue.def.section(name).unwrap()].files[0].file;
        let cuewerk::clip::Clip::Memory(d) = l.open(file).unwrap() else { panic!() };
        expect.extend_from_slice(&d);
    }
    assert_eq!(r.audio.len(), expect.len());
    assert!(r.audio == expect, "first difference at frame {}", r.audio.iter().zip(&expect).position(|(a, b)| a != b).unwrap() / 2);
}

/// REQ-CORE-003: a sound on the SFX bus ducks the Music bus through its sidechain compressor, and only while it sounds.
#[test]
fn sfx_ducks_music() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "loop.wav", BAR, 0.25);
    wav(d, "boom.wav", RATE as usize / 2, 0.5);
    std::fs::write(d.join("p.kdl"), r#"cuewerk 1
bus "Music" { compressor sidechain="SFX" threshold=-30 ratio=4 attack=1 release=20; spectrum }
bus "SFX"
bus "Master" { limiter ceiling=0 }
sound "boom" "boom.wav" bus="SFX"
param "far" { volume "Music" 0 0 1 -12 }
cue "m" bpm=120 bus="Music" { section "l" next="l" { part "a" "loop.wav" } }
"#).unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &d.join("p.kdl")).unwrap();
    let r = offline::render(&lib, &pr, &pr.cues[0], &parse_ops("1.0 sound boom\n3.0 project_param far 1").unwrap(), 4.0).unwrap();
    let music = |frame: usize| at(&r, frame) - if (8000..12000).contains(&frame) { 0.5 } else { 0.0 };
    assert!(close(music(7999), 0.25));
    // Ducked while the boom sounds: 0.5 is 24 dB over -30 dBFS, cut by 3/4 of that to 18 dB.
    let ducked = music(11000);
    assert!(ducked < 0.25 * 10f32.powf(-15.0 / 20.0), "{ducked}");
    assert!(close(music(16000), 0.25), "back after the release: {}", music(16000));
    assert!(close(music(3 * RATE as usize + 100), 0.25 * 10f32.powf(-12.0 / 20.0)), "project param lowers the bus");
}

/// REQ-AMB-005: a sound played at a position on the listener's left comes out of the left only, faded by distance.
#[test]
fn positioned_sound_pans_and_fades() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "step.wav", 1000, 0.5);
    std::fs::write(d.join("p.kdl"), "cuewerk 1\nsound \"step\" \"step.wav\" near=1 far=11\n").unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &d.join("p.kdl")).unwrap();
    let (mut eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&pr).unwrap();
    ctl.set_listener([10.0, 0.0, 0.0], [0.0, 0.0, -1.0]).unwrap(); // facing +x, so the right is -z
    let id = ctl.play_sound_at("step", [10.0, 0.0, 6.0]).unwrap(); // 6 to the left: halfway from near to far
    let mut out = vec![0.0; 200];
    eng.render(&mut out);
    assert!((out[100] - 0.25).abs() < 1e-5 && out[101].abs() < 1e-6, "left {} right {}", out[100], out[101]);
    // It moves to the right while playing, then the listener walks up to it.
    ctl.move_sound(id, [10.0, 0.0, -6.0]).unwrap();
    eng.render(&mut out);
    assert!(out[100].abs() < 1e-6 && (out[101] - 0.25).abs() < 1e-5, "left {} right {}", out[100], out[101]);
    ctl.set_listener([10.0, 0.0, -5.0], [0.0, 0.0, -1.0]).unwrap();
    eng.render(&mut out);
    assert!(out[100].abs() < 1e-6 && (out[101] - 0.5).abs() < 1e-5, "within near: {} {}", out[100], out[101]);
}
