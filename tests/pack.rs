//! REQ-DATA-005 (ADR-0016): a packed project plays like its source folder.

use std::path::Path;

use cuewerk::clip::Library;
use cuewerk::engine;
use cuewerk::offline::{self, parse_ops};
use cuewerk::pack::{self, Cipher, Codec, Options};

const RATE: u32 = 8000;

fn project(d: &Path) {
    // A 1-bar intro, then a loop long enough to stream (12 s), a stinger and a sound; a tone, so Vorbis has
    // something to keep.
    let tone = |frames: usize, hz: f32| -> Vec<f32> {
        (0..frames).flat_map(|i| {
            let v = 0.3 * (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin();
            [v, v]
        }).collect()
    };
    offline::write_wav(&d.join("intro.wav"), RATE, &tone(16000, 220.0)).unwrap();
    offline::write_wav(&d.join("loop.wav"), RATE, &tone(16000 * 6, 330.0)).unwrap();
    offline::write_wav(&d.join("hit.wav"), RATE, &tone(800, 880.0)).unwrap();
    std::fs::create_dir(d.join("sfx")).unwrap();
    offline::write_wav(&d.join("sfx/boom.wav"), RATE, &tone(1200, 110.0)).unwrap();
    std::fs::write(d.join("p.kdl"), r#"cuewerk 1
sound "boom" "sfx/boom.wav"
cue "c" bpm=120 {
    section "a" next="b" { part "x" "intro.wav" }
    section "b" next="b" { part "x" "loop.wav"; marker "m" bar=3 }
    state "calm" parts="x" fade=1
    stinger "hit" "hit.wav"
}
"#).unwrap();
}

fn render(path: &Path, key: Option<[u8; 32]>) -> Result<offline::Render, String> {
    let lib = Library::new(RATE);
    lib.set_pack_key(key);
    let pr = engine::load_project(&lib, path).map_err(|e| e.to_string())?;
    let ops = parse_ops("1 stinger hit beat\n2 sound boom\n15 state calm").unwrap();
    offline::render(&lib, &pr, &pr.cues[0], &ops, 20.0)
}

#[test]
fn packs_play_like_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    project(d);
    let src = render(&d.join("p.kdl"), None).unwrap();

    // FLAC (24-bit) is the same audio within its rounding, and the same events.
    let flac = d.join("f.cwpack");
    pack::write(&d.join("p.kdl"), &flac, &Options { codec: Codec::Flac, quality: 0.0, cipher: Cipher::None, key: None }).unwrap();
    let f = render(&flac, None).unwrap();
    assert_eq!(f.audio.len(), src.audio.len());
    assert!(f.audio.iter().zip(&src.audio).all(|(a, b)| (a - b).abs() < 1e-6));
    assert_eq!(f.events, src.events);

    // Vorbis keeps every length and event; the sound is close.
    let vorbis = d.join("v.cwpack");
    let opts = Options { codec: Codec::Vorbis, quality: 0.6, cipher: Cipher::Light, key: None };
    let (_, size) = pack::write(&d.join("p.kdl"), &vorbis, &opts).unwrap();
    let v = render(&vorbis, None).unwrap();
    assert_eq!(v.audio.len(), src.audio.len());
    assert_eq!(v.events, src.events);
    let err = (v.audio.iter().zip(&src.audio).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / src.audio.len() as f32).sqrt();
    assert!(err < 0.01, "rms difference {err}");
    let wav_bytes: u64 = ["intro.wav", "loop.wav", "hit.wav", "sfx/boom.wav"].iter().map(|f| std::fs::metadata(d.join(f)).unwrap().len()).sum();
    assert!(size * 4 < wav_bytes, "{size} bytes from {wav_bytes}");
    // `light` hides the audio from a plain look at the file.
    assert!(!std::fs::read(&vorbis).unwrap().windows(4).any(|w| w == b"OggS"));
}

#[test]
fn keyed_packs_need_their_key() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    project(d);
    let key = [7u8; 32];
    let out = d.join("k.cwpack");
    pack::write(&d.join("p.kdl"), &out, &Options { codec: Codec::Flac, quality: 0.0, cipher: Cipher::Key, key: Some(key) }).unwrap();
    assert!(render(&out, None).err().unwrap().contains("set the pack key"));
    assert!(render(&out, Some([8u8; 32])).err().unwrap().contains("wrong pack key"));
    assert_eq!(render(&out, Some(key)).unwrap().events, render(&d.join("p.kdl"), None).unwrap().events);
}
