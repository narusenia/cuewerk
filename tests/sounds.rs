//! Sound variations: one of several files per play, by order, with drawn gain and pitch (e.g. footsteps).

use cuewerk::clip::Library;
use cuewerk::engine;
use cuewerk::offline;

const RATE: u32 = 8000;

/// Plays `sound` `n` times and returns which file each play used (files are DC levels 0.1, 0.2, ...).
fn plays(order: &str, extra: &str, n: usize) -> Vec<f32> {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for i in 0..4 {
        offline::write_wav(&d.join(format!("s{i}.wav")), RATE, &vec![0.1 * (i + 1) as f32; 100 * 2]).unwrap();
    }
    let kdl = format!(
        "cuewerk 1\nsound \"step\" order=\"{order}\" seed=5 {{\n    file \"s0.wav\"; file \"s1.wav\"; file \"s2.wav\"; file \"s3.wav\"\n    {extra}\n}}\n"
    );
    std::fs::write(d.join("p.kdl"), kdl).unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &d.join("p.kdl")).unwrap();
    let (mut eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&pr).unwrap();
    let mut out = vec![0.0; 200 * 2];
    (0..n)
        .map(|_| {
            ctl.play_sound("step").unwrap();
            eng.render(&mut out);
            out[0]
        })
        .collect()
}

fn files(levels: &[f32]) -> Vec<usize> {
    levels.iter().map(|l| (l / 0.1).round() as usize - 1).collect()
}

#[test]
fn sequence_goes_round() {
    assert_eq!(files(&plays("sequence", "", 6)), vec![0, 1, 2, 3, 0, 1]);
}

#[test]
fn shuffle_plays_each_once_per_round_never_twice_in_a_row() {
    let f = files(&plays("shuffle", "", 40));
    for round in f.chunks(4) {
        let mut r = round.to_vec();
        r.sort();
        assert_eq!(r, vec![0, 1, 2, 3], "{f:?}");
    }
    assert!(f.windows(2).all(|w| w[0] != w[1]), "{f:?}");
}

#[test]
fn random_never_repeats_and_replays_from_its_seed() {
    let f = files(&plays("random", "", 60));
    assert!(f.windows(2).all(|w| w[0] != w[1]), "{f:?}");
    assert!((0..4).all(|k| f.contains(&k)), "{f:?}");
    assert_eq!(f, files(&plays("random", "", 60)));
}

#[test]
fn gain_and_pitch_are_drawn_per_play() {
    // Gain: levels stay within -6..0 dB of the file's.
    let levels = plays("sequence", "gain -6 0", 40);
    for (i, l) in levels.iter().enumerate() {
        let db = 20.0 * (l / (0.1 * (i % 4 + 1) as f32)).log10();
        assert!((-6.0 - 1e-3..=1e-3).contains(&db), "{db} dB");
    }
    // Pitch an octave up: 100 frames play in about 50.
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    offline::write_wav(&d.join("a.wav"), RATE, &vec![0.5; 100 * 2]).unwrap();
    std::fs::write(d.join("p.kdl"), "cuewerk 1\nsound \"up\" { file \"a.wav\"; pitch 12 12 }\n").unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &d.join("p.kdl")).unwrap();
    let (mut eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&pr).unwrap();
    ctl.play_sound("up").unwrap();
    let mut out = vec![0.0; 200 * 2];
    eng.render(&mut out);
    let heard = out.iter().step_by(2).filter(|v| **v != 0.0).count();
    assert!((49..=50).contains(&heard), "{heard} frames");
}
