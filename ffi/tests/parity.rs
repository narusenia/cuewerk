//! REQ-BIND-005: the C ABI (used by Unity) renders the same samples as the Rust engine used by the Godot
//! binding and by offline renders, whatever block size the host asks for.

use cuewerk::clip::Library;
use cuewerk::engine;
use cuewerk::offline::{self, parse_ops};
use cuewerk_ffi::*;

const RATE: u32 = 8000;

fn wav(dir: &std::path::Path, name: &str, frames: usize, f: impl Fn(usize) -> f32) {
    let data: Vec<f32> = (0..frames).flat_map(|i| [f(i), f(i) * 0.5]).collect();
    offline::write_wav(&dir.join(name), RATE, &data).unwrap();
}

#[test]
fn c_abi_renders_like_the_engine() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(d, "drums.wav", 32000, |i| ((i % 400) as f32 / 400.0) - 0.5);
    wav(d, "bass.wav", 32000, |i| (i as f32 * 0.05).sin() * 0.4);
    wav(d, "boom.wav", 3000, |i| (i as f32 * 0.02).sin() * 0.9);
    let kdl = d.join("p.kdl");
    std::fs::write(&kdl, r#"cuewerk 1
bus "Music" { compressor sidechain="SFX" threshold=-24 ratio=4; lowpass }
bus "Room" send="SFX" { reverb room=0.6 wet=0.3 }
bus "SFX"
bus "Master" { limiter ceiling=-1 }
param "far" { lowpass "Music" 0 4000 1 300 }
sound "boom" "boom.wav" bus="Room"
cue "c" bpm=120 bus="Music" {
    section "loop" next="loop" { part "drums" "drums.wav"; part "bass" "bass.wav" }
    state "calm" parts="drums" fade=2
}
"#).unwrap();

    // The engine, through the offline renderer.
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &kdl).unwrap();
    let ops = parse_ops("0 state calm\n1.0 sound boom\n2.0 project_param far 0.7").unwrap();
    let expect = offline::render(&lib, &pr, &pr.cues[0], &ops, 4.0).unwrap().audio;

    // The C ABI, in 500-frame blocks (any divisor of the op frames).
    unsafe {
        let sys = cw_new(RATE);
        let path = kdl.to_str().unwrap();
        assert_eq!(cw_load_project(sys, path.as_ptr(), path.len() as i32), 0);
        let id = cw_play(sys, "c".as_ptr(), 1);
        assert!(id > 0);
        assert_eq!(cw_set_state(sys, id as u32, "calm".as_ptr(), 4), 0);
        let eng = cw_take_engine(sys);
        let mut got = vec![0.0f32; expect.len()];
        for (i, chunk) in got.chunks_mut(1000).enumerate() {
            match i * 500 {
                8000 => assert_eq!(cw_play_sound(sys, "boom".as_ptr(), 4), 0),
                16000 => assert_eq!(cw_set_project_param(sys, "far".as_ptr(), 3, 0.7), 0),
                _ => {}
            }
            cw_render(eng, chunk.as_mut_ptr(), (chunk.len() / 2) as i32, 2);
        }
        assert!(got == expect, "first difference at sample {:?}", got.iter().zip(&expect).position(|(a, b)| a != b));

        // Errors come back as -1 with a message.
        assert_eq!(cw_set_state(sys, id as u32, "nope".as_ptr(), 4), -1);
        let mut buf = [0u8; 128];
        let n = cw_last_error(sys, buf.as_mut_ptr(), 128) as usize;
        assert!(std::str::from_utf8(&buf[..n]).unwrap().contains("nope"));

        // Other channel counts: left/right then silence, or the average.
        let mut six = vec![1.0f32; 6 * 100];
        cw_render(eng, six.as_mut_ptr(), 100, 6);
        assert!(six.chunks(6).all(|f| f[2..].iter().all(|&v| v == 0.0)));
        let mut events = [CwEvent { player: 0, kind: 0, value: 0, index: 0, frame: 0, song: 0 }; 256];
        assert!(cw_poll(sys, events.as_mut_ptr(), 256) > 0);

        // Hot reload: nothing saved, then a broken save keeps the old content, then a good one reloads.
        assert_eq!(cw_reload(sys), 0);
        let good = std::fs::read_to_string(&kdl).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(&kdl, "cuewerk 1\ncue \"c\" bpm=120 {\n    section \"a\" { part \"x\" \"gone.wav\" }\n}\n").unwrap();
        assert_eq!(cw_reload(sys), -1);
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(&kdl, good + "\n").unwrap();
        assert_eq!(cw_reload(sys), 1);
        cw_free_engine(eng);
        cw_free(sys);
    }
}
