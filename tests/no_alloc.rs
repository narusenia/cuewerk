//! REQ-CORE-001: rendering never allocates. Its own test binary, because it swaps the global allocator.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use cuewerk::Timing;
use cuewerk::clip::Library;
use cuewerk::engine;

#[global_allocator]
static A: AllocDisabler = AllocDisabler;

#[test]
fn render_does_not_allocate() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let rate = 8000;
    let w = |name: &str, frames: usize| cuewerk::offline::write_wav(&d.join(name), rate, &vec![0.3; frames * 2]).unwrap();
    w("intro.wav", 16000);
    w("loop.wav", 16000 * 12); // 24 s: streamed
    w("bass.wav", 16000 * 12);
    w("outro.wav", 16000);
    w("hit.wav", 500);
    std::fs::write(d.join("a.kdl"), r#"cuewerk 1
cue "a" bpm=120 {
    section "intro" next="loop" { part "all" "intro.wav" }
    section "loop" next="loop" { part "drums" "loop.wav"; part "bass" "bass.wav"; marker "m" bar=2 }
    section "outro" { part "all" "outro.wav" }
    state "calm" parts="drums" fade=2
    param "danger" { volume "bass" 0 -20 1 0; lowpass 0 4000 1 500 }
    stinger "hit" "hit.wav"
}"#).unwrap();
    let lib = Library::new(rate);
    let cue = engine::load_file(&lib, &d.join("a.kdl")).unwrap().remove(0);
    let (mut eng, mut ctl) = engine::new(rate);
    let id = ctl.play(&cue).unwrap();
    let mut buf = vec![0.0f32; 4096 * 2];
    let mut step = |eng: &mut engine::Engine, ctl: &mut engine::Controller, n: usize| {
        for _ in 0..n {
            lib.pump();
            assert_no_alloc(|| eng.render(&mut buf[..700 * 2]));
            ctl.poll();
        }
    };
    step(&mut eng, &mut ctl, 30);
    ctl.set_state(id, "calm").unwrap();
    ctl.set_param(id, "danger", 0.6).unwrap();
    ctl.stinger(id, "hit", Timing::Beat).unwrap();
    ctl.duck(id, 6.0, 1.0, 1.0, Timing::Bar).unwrap();
    ctl.at_bar(id, 6, 1).unwrap();
    ctl.go(id, "loop", Some(Timing::Bar), 1.0).unwrap();
    step(&mut eng, &mut ctl, 200);
    ctl.go_after(id, "outro", 20, Some(Timing::Every(2))).unwrap();
    ctl.seek(id, 10.0).unwrap();
    step(&mut eng, &mut ctl, 400);
    let _ = ctl.stop(id); // the outro may already have ended the cue
    step(&mut eng, &mut ctl, 2);
}
