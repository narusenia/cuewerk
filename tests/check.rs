//! REQ-TOOL-003, REQ-DATA-004: `cuewerk check` passes clean data and fails on broken references.

use std::process::Command;

fn check(dir: &std::path::Path, kdl: &str) -> (bool, String) {
    std::fs::write(dir.join("p.kdl"), kdl).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cuewerk")).arg("check").arg(dir.join("p.kdl")).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

#[test]
fn check_finds_broken_references() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    cuewerk::offline::write_wav(&d.join("a.wav"), 48000, &vec![0.1; 96000 * 2]).unwrap();
    let ok = "cuewerk 1\ncue \"c\" bpm=120 {\n    section \"a\" next=\"a\" { part \"x\" \"a.wav\" }\n    state \"s\" parts=\"x\"\n}\n";
    let (pass, text) = check(d, ok);
    assert!(pass, "{text}");

    let (pass, text) = check(d, &ok.replace("parts=\"x\"", "parts=\"y\""));
    assert!(!pass && text.contains("\"y\""), "a missing part: {text}");
    let (pass, text) = check(d, &ok.replace("a.wav", "gone.wav"));
    assert!(!pass && text.contains("gone.wav"), "a missing file: {text}");
}
