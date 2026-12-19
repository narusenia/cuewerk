//! `cuewerk render <file.kdl> [--cue NAME] [--ops FILE] [--length SECS] [--rate HZ] -o OUT.wav` (REQ-TOOL-001)

use std::path::PathBuf;
use std::process::ExitCode;

use cuewerk::clip::Library;
use cuewerk::{engine, offline};

const USAGE: &str = "usage: cuewerk render <file.kdl> [--cue NAME] [--ops FILE] [--length SECS] [--rate HZ] -o OUT.wav";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cuewerk: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let mut it = args.into_iter();
    if it.next().as_deref() != Some("render") {
        return Err(USAGE.into());
    }
    let (mut file, mut cue, mut ops, mut out) = (None, None, None, None);
    let (mut length, mut rate) = (600.0, 48000u32);
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--cue" => cue = Some(val()?),
            "--ops" => ops = Some(PathBuf::from(val()?)),
            "--length" => length = val()?.parse().map_err(|_| "bad --length")?,
            "--rate" => rate = val()?.parse().map_err(|_| "bad --rate")?,
            "-o" => out = Some(PathBuf::from(val()?)),
            _ if file.is_none() && !a.starts_with('-') => file = Some(PathBuf::from(a)),
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let (Some(file), Some(out)) = (file, out) else { return Err(USAGE.into()) };
    let lib = Library::new(rate);
    let project = engine::load_project(&lib, &file).map_err(|e| e.to_string())?;
    let cues = &project.cues;
    let cue = match &cue {
        Some(name) => cues.iter().find(|c| &c.def.name == name).ok_or_else(|| format!("no cue \"{name}\" in {}", file.display()))?,
        None => cues.first().ok_or_else(|| format!("no cue in {}", file.display()))?,
    };
    let ops = match ops {
        Some(p) => {
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            offline::parse_ops(&text).map_err(|e| format!("{}: {e}", p.display()))?
        }
        None => vec![],
    };
    let r = offline::render(&lib, &project, cue, &ops, length)?;
    offline::write_wav(&out, rate, &r.audio)?;
    eprintln!("{}: {:.3} s, {} events", out.display(), r.audio.len() as f64 / 2.0 / rate as f64, r.events.len());
    Ok(())
}
