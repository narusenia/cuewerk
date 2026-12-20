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

/// A project with a looping sound "hum" (a 100-frame DC level of 0.5) and a one-shot "tick", and its engine.
fn looping(dir: &std::path::Path, extra: &str) -> (engine::Engine, engine::Controller) {
    offline::write_wav(&dir.join("a.wav"), RATE, &vec![0.5; 100 * 2]).unwrap();
    std::fs::write(dir.join("p.kdl"), format!("cuewerk 1\nsound \"hum\" \"a.wav\" loop=#true\nsound \"tick\" \"a.wav\"\n{extra}")).unwrap();
    let lib = Library::new(RATE);
    let pr = engine::load_project(&lib, &dir.join("p.kdl")).unwrap();
    let (eng, mut ctl) = engine::new(RATE);
    ctl.set_project(&pr).unwrap();
    (eng, ctl)
}

#[test]
fn looping_sounds_play_until_stopped_and_report_their_end() {
    let dir = tempfile::tempdir().unwrap();
    let (mut eng, mut ctl) = looping(dir.path(), "");
    let hum = ctl.play_sound("hum").unwrap();
    let tick = ctl.play_sound("tick").unwrap();
    let mut out = vec![0.0; 1000 * 2];
    eng.render(&mut out);
    // Both for 100 frames, then the loop alone, with no gap at its seams.
    assert!(out[..200].iter().all(|v| *v == 1.0) && out[200..].iter().all(|v| *v == 0.5));
    let ended: Vec<_> = ctl.poll().into_iter().map(|e| (e.player, e.kind)).collect();
    assert_eq!(ended, vec![(0, engine::EventKind::SoundEnded(tick))]);
    // A 10 ms (80 frame) fade-out, then silence and its end.
    ctl.stop_sound(hum, 0.01).unwrap();
    eng.render(&mut out);
    assert!(out[0] > 0.49 && out[2 * 40] < 0.26 && out[2 * 40] > 0.24, "{} {}", out[0], out[80]);
    assert!(out[2 * 80..].iter().all(|v| *v == 0.0));
    assert_eq!(ctl.poll().into_iter().map(|e| e.kind).collect::<Vec<_>>(), vec![engine::EventKind::SoundEnded(hum)]);
}

#[test]
fn playing_sounds_go_on_across_a_project_switch_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let (mut eng, mut ctl) = looping(dir.path(), "");
    ctl.play_sound("hum").unwrap();
    let mut out = vec![0.0; 300 * 2];
    eng.render(&mut out);
    // The new project lists the sounds the other way round and makes "hum" quieter.
    std::fs::write(dir.path().join("q.kdl"), "cuewerk 1\nsound \"tick\" \"a.wav\"\nsound \"hum\" \"a.wav\" loop=#true gain=-6.0206\n").unwrap();
    let pr = engine::load_project(&Library::new(RATE), &dir.path().join("q.kdl")).unwrap();
    ctl.reload(&pr).unwrap();
    eng.render(&mut out);
    assert!((out[100] - 0.25).abs() < 1e-4, "{}", out[100]);
}

#[test]
fn sounds_that_cannot_play_on_still_report_their_end() {
    let dir = tempfile::tempdir().unwrap();
    let (mut eng, mut ctl) = looping(dir.path(), "");
    let mut out = vec![0.0; 10 * 2];
    // Beyond the 64 voices, a play is dropped at once.
    let ids: Vec<_> = (0..65).map(|_| ctl.play_sound("hum").unwrap()).collect();
    eng.render(&mut out);
    assert_eq!(ctl.poll().into_iter().map(|e| e.kind).collect::<Vec<_>>(), vec![engine::EventKind::SoundEnded(ids[64])]);
    // A project without "hum" ends every playing hum.
    std::fs::write(dir.path().join("q.kdl"), "cuewerk 1\nsound \"tick\" \"a.wav\"\n").unwrap();
    let pr = engine::load_project(&Library::new(RATE), &dir.path().join("q.kdl")).unwrap();
    ctl.reload(&pr).unwrap();
    eng.render(&mut out);
    assert_eq!(ctl.poll().len(), 64);
    // An empty file cannot loop.
    offline::write_wav(&dir.path().join("e.wav"), RATE, &[]).unwrap();
    std::fs::write(dir.path().join("e.kdl"), "cuewerk 1\nsound \"e\" \"e.wav\" loop=#true\n").unwrap();
    let e = engine::load_project(&Library::new(RATE), &dir.path().join("e.kdl")).err().unwrap();
    assert!(e.to_string().contains("empty"), "{e}");
}

#[test]
fn positioned_sounds_take_the_new_distances_after_a_project_switch() {
    let dir = tempfile::tempdir().unwrap();
    let (mut eng, mut ctl) = looping(dir.path(), "");
    std::fs::write(dir.path().join("p.kdl"), "cuewerk 1\nsound \"hum\" \"a.wav\" loop=#true near=1 far=100\n").unwrap();
    let pr = engine::load_project(&Library::new(RATE), &dir.path().join("p.kdl")).unwrap();
    ctl.reload(&pr).unwrap();
    ctl.play_sound_at("hum", [0.0, 0.0, 10.0]).unwrap();
    let mut out = vec![0.0; 100 * 2];
    eng.render(&mut out);
    assert!(out[0] > 0.1, "{}", out[0]);
    // Now silent from 5 on: the sound at 10 must go quiet without moving.
    std::fs::write(dir.path().join("q.kdl"), "cuewerk 1\nsound \"hum\" \"a.wav\" loop=#true near=1 far=5\n").unwrap();
    let pr = engine::load_project(&Library::new(RATE), &dir.path().join("q.kdl")).unwrap();
    ctl.reload(&pr).unwrap();
    eng.render(&mut out);
    assert!(out.iter().all(|v| *v == 0.0), "{}", out[0]);
}
