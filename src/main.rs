//! `cuewerk render <file.kdl> [--cue NAME] [--ops FILE] [--length SECS] [--rate HZ] -o OUT.wav` (REQ-TOOL-001)
//! `cuewerk play <file.kdl> [--cue NAME]` (REQ-TOOL-002)

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use cuewerk::clip::Library;
use cuewerk::device::Device;
use cuewerk::{EventKind, engine, offline};

const USAGE: &str = "usage: cuewerk render <file.kdl> [--cue NAME] [--ops FILE] [--length SECS] [--rate HZ] -o OUT.wav
       cuewerk play <file.kdl> [--cue NAME]";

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
    match it.next().as_deref() {
        Some("render") => {}
        Some("play") => return play(it.collect()),
        _ => return Err(USAGE.into()),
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

/// Plays a cue on the default output device. Each line on stdin is an op without its time, as in an ops file
/// (`state calm`, `go outro bar`, `param intensity 0.8`, `sound hit`); `q` quits.
fn play(args: Vec<String>) -> Result<(), String> {
    let (mut file, mut cue) = (None, None);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--cue" => cue = Some(it.next().ok_or("--cue needs a value")?),
            _ if file.is_none() && !a.starts_with('-') => file = Some(PathBuf::from(a)),
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let file = file.ok_or(USAGE)?;
    let device = Device::default_output()?;
    let (rate, channels) = (device.rate(), device.channels());
    let lib = Arc::new(Library::new(rate));
    let _worker = lib.spawn_worker();
    let project = engine::load_project(&lib, &file).map_err(|e| e.to_string())?;
    let cue = match &cue {
        Some(name) => project.cue(name).ok_or_else(|| format!("no cue \"{name}\" in {}", file.display()))?,
        None => project.cues.first().ok_or_else(|| format!("no cue in {}", file.display()))?,
    }
    .clone();
    let (engine, mut ctl) = engine::new(rate);
    ctl.set_project(&project).map_err(|e| e.to_string())?;
    let id = ctl.play(&cue).map_err(|e| e.to_string())?;
    let output = device.start(engine)?;

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    eprintln!("{} at {rate} Hz, {} channels. Type an op (e.g. `state calm`) and Enter; `q` quits.", cue.def.name, channels);
    let meter = cue.def.meter as i64;
    let (mut pending, mut section, mut beat, mut shown) = (std::collections::VecDeque::new(), String::from("-"), -1i64, (0f64, -2i64));
    loop {
        if output.failed() {
            return Err("the output device failed".into());
        }
        ctl.clock.output_latency = output.latency();
        pending.extend(ctl.poll());
        let now = ctl.clock.heard_time();
        while pending.front().is_some_and(|e: &cuewerk::Event| e.frame as f64 / rate as f64 <= now) {
            let e = pending.pop_front().unwrap();
            match e.kind {
                EventKind::Beat(b) => beat = b,
                EventKind::Section(i) => section = cue.def.sections[i].name.clone(),
                EventKind::Scheduled { section: i, bar } => eprintln!("\r{} scheduled at bar {bar}{:20}", cue.def.sections[i].name, ""),
                EventKind::Ended => {
                    eprintln!("\rended{:40}", "");
                    return Ok(());
                }
                _ => {}
            }
        }
        if (output.latency(), beat) != shown {
            shown = (output.latency(), beat);
            let (bar, b) = if beat < 0 { (0, 0) } else { (beat.div_euclid(meter) + 1, beat.rem_euclid(meter) + 1) };
            eprint!("\rbar {bar:>4}  beat {b}/{meter}  {section:<12}  latency {:.1} ms   ", output.latency() * 1000.0);
            let _ = std::io::stderr().flush();
        }
        while let Ok(line) = rx.try_recv() {
            let line = line.trim();
            if line == "q" {
                return Ok(());
            }
            if line.is_empty() {
                continue;
            }
            let r = offline::parse_ops(&format!("0 {line}")).and_then(|ops| offline::apply(&mut ctl, id, &ops[0].kind).map_err(|e| e.to_string()));
            match r {
                Ok(()) => eprintln!("\r> {line}{:40}", ""),
                Err(e) => eprintln!("\r{e}{:30}", ""),
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
