//! REQ-MUSIC-008: cue templates and roles. Parts are constant (DC) levels, so the level says what plays.

use std::path::Path;

use cuewerk::clip::Library;
use cuewerk::data::{self, Target};
use cuewerk::engine;
use cuewerk::offline::{self, parse_ops};

const RATE: u32 = 8000;
/// One bar at 120 BPM in 4/4.
const BAR: usize = 16000;

const TEMPLATES: &str = r#"cuewerk 1
template "battle" meter=4 {
    state "calm" parts="@pad"
    state "boss" section="@climax" at="now"
    param "danger" default=1 { volume "@rhythm" 0 -120 1 0 }
    stinger "win" "win.wav"
}
template "boss" use="battle" {
    state "rage" parts="@rhythm,@pad"
    state "calm" parts="@pad,@rhythm"
}
"#;

const CUES: &str = r#"
cue "a" bpm=120 use="boss" {
    section "loop" next="loop" {
        part "drums" "drums.wav" role="rhythm"
        part "pad" "pad.wav" role="pad"
    }
    section "top" role="climax" next="loop" { part "lead" "lead.wav" role="rhythm,loud" }
}
cue "b" bpm=120 use="battle" {
    section "main" next="main" {
        part "beat" "drums.wav" role="rhythm"
        part "perc" "drums.wav" role="rhythm"
        part "strings" "pad.wav" role="pad"
    }
    section "peak" role="climax" { part "strings" "pad.wav" role="pad" }
    state "calm" parts="@pad" fade=4
}
"#;

fn parse(src: &str) -> Result<data::Project, String> {
    data::parse(src, Path::new("/t/p.kdl")).map_err(|e| e.to_string())
}

#[test]
fn cues_with_different_parts_share_a_template_by_role() {
    let p = parse(&format!("{TEMPLATES}{CUES}")).unwrap();
    let (a, b) = (p.cue("a").unwrap(), p.cue("b").unwrap());
    let parts = |c: &data::Cue, s: &str| c.states[c.state(s).unwrap()].parts.clone().unwrap();
    // "a" uses "boss", which uses "battle": the nearer template's "calm" wins, "rage" is added.
    assert_eq!(parts(a, "calm"), vec![a.part("pad").unwrap(), a.part("drums").unwrap(), a.part("lead").unwrap()]);
    assert_eq!(parts(a, "rage").len(), 3);
    assert_eq!(a.states[a.state("boss").unwrap()].section, a.section("top"));
    // "b" overrides "calm" itself and has two rhythm parts.
    let calm = &b.states[b.state("calm").unwrap()];
    assert_eq!((calm.parts.clone().unwrap(), calm.fade_beats), (vec![b.part("strings").unwrap()], 4.0));
    let vols = |c: &data::Cue| c.params[c.param("danger").unwrap()].targets.iter().map(|t| t.target.clone()).collect::<Vec<_>>();
    assert_eq!(vols(b), vec![Target::Volume(b.part("beat").unwrap()), Target::Volume(b.part("perc").unwrap())]);
    assert_eq!(vols(a).len(), 2);
    assert!(a.stinger("win").is_some() && b.stinger("win").is_some());
    assert_eq!(a.meter, 4);
}

#[test]
fn template_mistakes_are_load_errors_naming_the_cue() {
    let cue = |body: &str| format!("{TEMPLATES}cue \"c\" bpm=120 use=\"battle\" {{ {body} }}");
    // The "boss" state needs one climax section.
    let e = parse(&cue(r#"section "s" { part "x" "x.wav" }"#)).unwrap_err();
    assert!(e.contains("no section has role \"climax\"") && e.contains("(in cue \"c\")"), "{e}");
    let e = parse(&cue(r#"section "s" role="climax" { part "x" "x.wav" }; section "t" role="climax" { part "x" "x.wav" }"#)).unwrap_err();
    assert!(e.contains("two sections have role \"climax\""), "{e}");
    let e = parse("cuewerk 1\ntemplate \"x\" use=\"y\" {}\ntemplate \"y\" use=\"x\" {}\n").unwrap_err();
    assert!(e.contains("uses itself"), "{e}");
    let e = parse("cuewerk 1\ncue \"c\" bpm=120 use=\"nope\" { section \"s\" { part \"x\" \"x.wav\" } }\n").unwrap_err();
    assert!(e.contains("unknown template \"nope\""), "{e}");
    let e = parse("cuewerk 1\ncue \"c\" bpm=120 { section \"s\" { part \"@x\" \"x.wav\" } }\n").unwrap_err();
    assert!(e.contains("roles"), "{e}");
    // A part role nobody has is fine: the state changes nothing there.
    parse(&cue(r#"section "s" role="climax" { part "x" "x.wav" }"#)).unwrap();
}

#[test]
fn game_calls_name_parts_and_sections_by_role() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (f, level) in [("drums.wav", 0.2), ("pad.wav", 0.4), ("lead.wav", 0.05), ("win.wav", 0.0)] {
        offline::write_wav(&d.join(f), RATE, &vec![level; BAR * 2]).unwrap();
    }
    std::fs::write(d.join("p.kdl"), format!("{TEMPLATES}{CUES}")).unwrap();
    let lib = Library::new(RATE);
    let project = engine::load_project(&lib, &d.join("p.kdl")).unwrap();
    let cue = project.cue("a").unwrap().clone();
    let level = |ops: &str, frame: usize| {
        let r = offline::render(&lib, &project, &cue, &parse_ops(ops).unwrap(), 2.0).unwrap();
        r.audio[frame * 2]
    };
    assert!((level("", 100) - 0.6).abs() < 1e-5);
    // Every rhythm part off: the pad alone.
    assert!((level("0 part @rhythm off", 100) - 0.4).abs() < 1e-5);
    // To the climax section (its lead part only).
    assert!((level("0 go @climax now", 1000) - 0.05).abs() < 1e-5);
}
