//! REQ-DATA-003: hot reload keeps a playing cue where it is, and a broken save keeps the old content.

use std::path::Path;
use std::time::Duration;

use cuewerk::EventKind;
use cuewerk::clip::Library;
use cuewerk::engine;
use cuewerk::offline;
use cuewerk::reload::HotReload;

const RATE: u32 = 8000;
/// 120 BPM at 8 kHz.
const BAR: usize = 16000;

fn wav(dir: &Path, name: &str, frames: usize, level: f32) {
    offline::write_wav(&dir.join(name), RATE, &vec![level; frames * 2]).unwrap();
}

fn kdl(file: &str, extra: &str) -> String {
    format!(
        "cuewerk 1\ncue \"c\" bpm=120 {{\n    section \"a\" next=\"a\" {{ part \"x\" \"{file}\" }}\n    {extra}\n}}\n"
    )
}

#[test]
fn saving_switches_content_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "lo.wav", BAR, 0.2);
    wav(d, "hi.wav", BAR, 0.6);
    let path = d.join("p.kdl");
    std::fs::write(&path, kdl("lo.wav", "")).unwrap();
    let lib = Library::new(RATE);
    let p = engine::load_project(&lib, &path).unwrap();
    let mut hr = HotReload::new(&path, &p.def);
    hr.interval = Duration::ZERO;
    let (mut eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&p).unwrap();
    let id = ctl.play(&p.cues[0]).unwrap();
    let mut out = vec![0.0; 20000 * 2];
    eng.render(&mut out);
    assert!((out[2 * 19999] - 0.2).abs() < 1e-6);
    assert!(hr.check(&lib, &mut ctl).is_none(), "nothing saved yet");

    // Save: the part now plays hi.wav, and a section is added.
    std::fs::write(
        &path,
        kdl("hi.wav", "section \"b\" { part \"x\" \"lo.wav\" }"),
    )
    .unwrap();
    let new = hr.check(&lib, &mut ctl).expect("a change").expect("loads");
    assert!(new.cue("c").unwrap().def.section("b").is_some());
    ctl.poll();
    let mut out = vec![0.0; (2 * BAR - 20000 + 100) * 2];
    eng.render(&mut out);
    assert!(
        (out[0] - 0.6).abs() < 1e-6,
        "new content from the next frame: {}",
        out[0]
    );
    // Still bar 1 of the loop: the next bar (2) starts at frame 32000, not a restart at 20000.
    let bars: Vec<(i64, u64)> = ctl
        .poll()
        .iter()
        .filter_map(|e| {
            if let EventKind::Bar(b) = e.kind {
                Some((b, e.frame))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(bars, vec![(2, 2 * BAR as u64)]);
    let _ = id;
}

#[test]
fn broken_save_keeps_the_old_content() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "lo.wav", BAR, 0.2);
    let path = d.join("p.kdl");
    std::fs::write(&path, kdl("lo.wav", "")).unwrap();
    let lib = Library::new(RATE);
    let p = engine::load_project(&lib, &path).unwrap();
    let mut hr = HotReload::new(&path, &p.def);
    hr.interval = Duration::ZERO;
    let (mut eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&p).unwrap();
    ctl.play(&p.cues[0]).unwrap();
    let mut out = vec![0.0; 200];
    eng.render(&mut out);

    std::fs::write(
        &path,
        "cuewerk 1\ncue \"c\" bpm=120 {\n    section \"a\" { part \"x\" \"missing.wav\" }\n}\n",
    )
    .unwrap();
    let Err(err) = hr.check(&lib, &mut ctl).expect("a change") else {
        panic!("loaded a missing file")
    };
    assert!(err.contains("missing.wav"), "{err}");
    eng.render(&mut out);
    assert!((out[0] - 0.2).abs() < 1e-6, "old content plays on");

    // Fixing it reloads.
    std::fs::write(&path, kdl("lo.wav", "")).unwrap();
    assert!(hr.check(&lib, &mut ctl).expect("a change").is_ok());
}

#[test]
fn scheduled_switches_and_stingers_survive_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "lo.wav", BAR, 0.2);
    wav(d, "hi.wav", BAR, 0.6);
    wav(d, "b.wav", BAR, 0.1);
    wav(d, "hit.wav", 100, 0.05);
    let path = d.join("p.kdl");
    let extra = "section \"b\" next=\"b\" { part \"x\" \"b.wav\" }\n    stinger \"hit\" \"hit.wav\"";
    std::fs::write(&path, kdl("lo.wav", extra)).unwrap();
    let lib = Library::new(RATE);
    let p = engine::load_project(&lib, &path).unwrap();
    let mut hr = HotReload::new(&path, &p.def);
    hr.interval = Duration::ZERO;
    let (mut eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&p).unwrap();
    let id = ctl.play(&p.cues[0]).unwrap();
    let mut out = vec![0.0; 20000 * 2];
    eng.render(&mut out);
    // Both due at the next bar (frame 32000), then a save before it comes.
    ctl.go(id, "b", Some(cuewerk::Timing::Bar), 0.0).unwrap();
    ctl.stinger(id, "hit", cuewerk::Timing::Bar).unwrap();
    eng.render(&mut vec![0.0; 2]);
    ctl.poll();
    std::fs::write(&path, kdl("hi.wav", extra)).unwrap();
    hr.check(&lib, &mut ctl).expect("a change").expect("loads");
    let mut out = vec![0.0; (2 * BAR - 20001 + 10) * 2];
    eng.render(&mut out);
    let at = |frame: usize| out[(frame - 20001) * 2];
    assert!((at(2 * BAR - 1) - 0.6).abs() < 1e-6, "new content before the bar");
    assert!((at(2 * BAR) - 0.15).abs() < 1e-6, "section b and the stinger at the bar: {}", at(2 * BAR));
    let sections: Vec<u64> = ctl.poll().iter().filter(|e| matches!(e.kind, EventKind::Section(1))).map(|e| e.frame).collect();
    assert_eq!(sections, vec![2 * BAR as u64]);
}
