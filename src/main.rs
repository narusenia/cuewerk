//! `cuewerk render <file.kdl> [--cue NAME] [--ops FILE] [--length SECS] [--rate HZ] -o OUT.wav` (REQ-TOOL-001)
//! `cuewerk play <file.kdl> [--cue NAME] [--buffer FRAMES] [--exclusive] [--tap SOUND]` (REQ-TOOL-002)
//! `cuewerk latency [--buffer FRAMES] [--exclusive] [--secs SECS]`: how closely the heard-time clock follows real time.
//! `cuewerk check <file.kdl|.cwp> [--gdscript OUT.gd] [--csharp OUT.cs] [--class NAME]` (REQ-TOOL-003, REQ-DATA-004):
//! loads everything the project names and writes name constants for game code.
//! `cuewerk pack <file.kdl> -o OUT.cwp [--codec vorbis|flac] [--quality Q] [--encrypt none|light|key] [--key-file F]`
//! (REQ-DATA-005): the release file. A key file holds 32 bytes, raw or as 64 hex digits.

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
       cuewerk play <file.kdl> [--cue NAME] [--buffer FRAMES] [--exclusive] [--tap SOUND]
       cuewerk latency [--buffer FRAMES] [--exclusive] [--secs SECS]
       cuewerk check <file.kdl|.cwp> [--gdscript OUT.gd] [--csharp OUT.cs] [--class NAME]
       cuewerk pack <file.kdl> -o OUT.cwp [--codec vorbis|flac] [--quality Q] [--encrypt none|light|key] [--key-file F]";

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
        Some("latency") => return latency(it.collect()),
        Some("pack") => return pack(it.collect()),
        Some("check") => return check(it.collect()),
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
/// (`state calm`, `go outro bar`, `param intensity 0.8`, `sound hit`); `q` quits. With `--tap SOUND`, an empty
/// line plays that sound, to hear how fast a hit sound answers.
fn play(args: Vec<String>) -> Result<(), String> {
    let (mut file, mut cue, mut tap, mut buffer, mut exclusive) = (None, None, None, 0, false);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--cue" => cue = Some(it.next().ok_or("--cue needs a value")?),
            "--tap" => tap = Some(it.next().ok_or("--tap needs a value")?),
            "--exclusive" => exclusive = true,
            "--buffer" => buffer = it.next().and_then(|v| v.parse().ok()).ok_or("bad --buffer")?,
            _ if file.is_none() && !a.starts_with('-') => file = Some(PathBuf::from(a)),
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let file = file.ok_or(USAGE)?;
    let mut device = Device::default_output()?;
    device.set_buffer_frames(buffer);
    device.set_exclusive(exclusive);
    let (rate, channels) = (device.rate(), device.channels());
    let lib = Arc::new(Library::new(rate));
    let _worker = lib.spawn_worker();
    let project = engine::load_project(&lib, &file).map_err(|e| e.to_string())?;
    let mut hot = cuewerk::reload::HotReload::new(&file, &project.def);
    let mut cue = match &cue {
        Some(name) => project.cue(name).ok_or_else(|| format!("no cue \"{name}\" in {}", file.display()))?,
        None => project.cues.first().ok_or_else(|| format!("no cue in {}", file.display()))?,
    }
    .clone();
    let (engine, mut ctl) = engine::new(rate);
    ctl.set_project(&project).map_err(|e| e.to_string())?;
    let id = ctl.play(&cue).map_err(|e| e.to_string())?;
    let output = device.start(engine)?;
    if let Some(why) = output.exclusive_error() {
        eprintln!("exclusive mode not used: {why}");
    }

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
    let (mut pending, mut section, mut beat, mut shown) = (std::collections::VecDeque::new(), String::from("-"), -1i64, (0i64, -2i64));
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
                // Events from before a reload may name sections the new cue lacks.
                EventKind::Section(i) => section = cue.def.sections.get(i).map_or("?", |s| &s.name).to_string(),
                EventKind::Scheduled { section: i, bar } => {
                    eprintln!("\r{} scheduled at bar {bar}{:20}", cue.def.sections.get(i).map_or("?", |s| &s.name), "")
                }
                EventKind::Ended => {
                    eprintln!("\rended{:40}", "");
                    return Ok(());
                }
                _ => {}
            }
        }
        // Redraw on a new beat, or when the latency moves by 0.1 ms.
        let now_shown = ((output.latency() * 10_000.0).round() as i64, beat);
        if now_shown != shown {
            shown = now_shown;
            let (bar, b) = if beat < 0 { (0, 0) } else { (beat.div_euclid(meter) + 1, beat.rem_euclid(meter) + 1) };
            eprint!("\rbar {bar:>4}  beat {b}/{meter}  {section:<12}  latency {:.1} ms, {} frames   ", output.latency() * 1000.0, output.callback_frames());
            let _ = std::io::stderr().flush();
        }
        match hot.check(&lib, &mut ctl) {
            Some(Ok(p)) => {
                if let Some(c) = p.cue(&cue.def.name) {
                    cue = Arc::clone(c);
                }
                eprintln!("\rreloaded {}{:30}", file.display(), "");
            }
            Some(Err(e)) => eprintln!("\rreload failed, the old content plays on: {e}"),
            None => {}
        }
        while let Ok(line) = rx.try_recv() {
            let line = line.trim();
            if line == "q" {
                return Ok(());
            }
            if line.is_empty() {
                if let Some(t) = &tap
                    && let Err(e) = ctl.play_sound(t)
                {
                    eprintln!("\r{e}{:30}", "");
                }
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

fn check(args: Vec<String>) -> Result<(), String> {
    let (mut file, mut gd, mut cs, mut class) = (None::<PathBuf>, None::<PathBuf>, None::<PathBuf>, None::<String>);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--gdscript" => gd = Some(PathBuf::from(val()?)),
            "--csharp" => cs = Some(PathBuf::from(val()?)),
            "--class" => class = Some(val()?),
            _ if file.is_none() && !a.starts_with('-') => file = Some(PathBuf::from(a)),
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let file = file.ok_or(USAGE)?;
    // Loading checks every name and opens every file, as a game would.
    // shortcut: decodes short files fully (and resamples to 48 kHz); fine for checks, slow for huge projects.
    let lib = Library::new(48000);
    let project = engine::load_project(&lib, &file).map_err(|e| e.to_string())?;
    let source = file.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    if let Some(out) = gd {
        let text = cuewerk::names::gdscript(&project.def, &source)?;
        std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    if let Some(out) = cs {
        let class = class.unwrap_or_else(|| cuewerk::names::pascal(&file.file_stem().unwrap_or_default().to_string_lossy()));
        let text = cuewerk::names::csharp(&project.def, &source, &class)?;
        std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    println!("{}: ok, {} cues, {} files", file.display(), project.def.cues.len(), project.def.files().len());
    Ok(())
}

fn pack(args: Vec<String>) -> Result<(), String> {
    use cuewerk::pack::{Cipher, Codec, Options};
    let mut opts = Options { codec: Codec::Vorbis, quality: 0.6, cipher: Cipher::None, key: None };
    let (mut file, mut out, mut key_file) = (None, None, None);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "-o" => out = Some(PathBuf::from(val()?)),
            "--codec" => {
                opts.codec = match val()?.as_str() {
                    "vorbis" => Codec::Vorbis,
                    "flac" => Codec::Flac,
                    v => return Err(format!("unknown codec {v}")),
                }
            }
            "--quality" => opts.quality = val()?.parse().ok().filter(|q| (-0.2..=1.0).contains(q)).ok_or("--quality is -0.2 to 1")?,
            "--encrypt" => opts.cipher = Cipher::parse(&val()?).ok_or("--encrypt is none, light or key")?,
            "--key-file" => key_file = Some(PathBuf::from(val()?)),
            _ if file.is_none() && !a.starts_with('-') => file = Some(PathBuf::from(a)),
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let (Some(file), Some(out)) = (file, out) else { return Err(USAGE.into()) };
    if let Some(k) = key_file {
        opts.key = Some(read_key(&k)?);
    }
    if opts.cipher == Cipher::Key && opts.key.is_none() {
        return Err("--encrypt key needs --key-file".into());
    }
    let (bytes_in, bytes_out) = cuewerk::pack::write(&file, &out, &opts)?;
    println!("{}: {:.2} MB from {:.2} MB", out.display(), bytes_out as f64 / 1e6, bytes_in as f64 / 1e6);
    Ok(())
}

/// 32 bytes, raw or as 64 hex digits.
fn read_key(path: &std::path::Path) -> Result<[u8; 32], String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Ok(k) = <[u8; 32]>::try_from(b.as_slice()) {
        return Ok(k);
    }
    let hex = std::str::from_utf8(&b).map(str::trim).unwrap_or("");
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    bytes.and_then(|v| v.try_into().ok()).ok_or_else(|| format!("{}: a key is 32 bytes, raw or as 64 hex digits", path.display()))
}

/// Plays silence for a while and compares the heard-time clock with the OS clock: the spread is the error a
/// hit judged on `heard_time()` picks up from the clock itself.
fn latency(args: Vec<String>) -> Result<(), String> {
    let (mut buffer, mut secs, mut exclusive) = (0, 5.0, false);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--buffer" => buffer = it.next().and_then(|v| v.parse().ok()).ok_or("bad --buffer")?,
            "--secs" => secs = it.next().and_then(|v| v.parse().ok()).ok_or("bad --secs")?,
            "--exclusive" => exclusive = true,
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let mut device = Device::default_output()?;
    let asked = device.set_buffer_frames(buffer);
    device.set_exclusive(exclusive);
    // Exclusive mode takes the frames as asked; the shared range does not apply.
    let asked = if exclusive { buffer } else { asked };
    let rate = device.rate();
    let (engine, mut ctl) = engine::new(rate);
    let output = device.start(engine)?;
    if let Some(why) = output.exclusive_error() {
        println!("exclusive mode not used: {why}");
    }
    std::thread::sleep(Duration::from_millis(500)); // let the stream settle
    let start = std::time::Instant::now();
    let mut samples = vec![];
    while start.elapsed().as_secs_f64() < secs {
        let now = std::time::Instant::now();
        samples.push((now.duration_since(start).as_secs_f64(), ctl.clock.mixer_time_at(now)));
        std::thread::sleep(Duration::from_micros(500));
    }
    if output.failed() {
        return Err("the output device failed".into());
    }
    let (spread, drift_ppm) = clock_spread(&samples);
    let mut abs: Vec<f64> = spread.iter().map(|e| e.abs()).collect();
    abs.sort_by(f64::total_cmp);
    let rms = (spread.iter().map(|e| e * e).sum::<f64>() / spread.len() as f64).sqrt();
    let pct = |p: f64| abs[((abs.len() - 1) as f64 * p) as usize] * 1000.0;
    println!(
        "device: {rate} Hz{}, {} frames a callback ({}), reported latency {:.1} ms{}",
        if output.exclusive() { ", exclusive" } else { "" },
        output.callback_frames(),
        if asked == 0 { "OS default".into() } else { format!("asked {asked}") },
        output.latency() * 1000.0,
        if output.realtime_denied() { ", real-time priority or low-latency mode denied" } else { "" }
    );
    println!("clock error over {secs} s ({} reads): rms {:.2} ms, p99 {:.2} ms, max {:.2} ms; drift {drift_ppm:.0} ppm", samples.len(), rms * 1000.0, pct(0.99), pct(1.0));
    Ok(())
}

/// Residuals of (wall, clock) samples around their least-squares line, and the line's slope off 1 in ppm.
fn clock_spread(samples: &[(f64, f64)]) -> (Vec<f64>, f64) {
    let n = samples.len() as f64;
    let (mx, my) = samples.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
    let (sxy, sxx) = samples.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + (x - mx) * (y - my), b + (x - mx) * (x - mx)));
    let slope = sxy / sxx;
    (samples.iter().map(|(x, y)| y - (my + slope * (x - mx))).collect(), (slope - 1.0) * 1e6)
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_spread_finds_the_line() {
        let s: Vec<(f64, f64)> = (0..100).map(|i| (i as f64, 2.0 + i as f64 * 1.0001 + if i % 2 == 0 { 0.001 } else { -0.001 })).collect();
        let (r, ppm) = super::clock_spread(&s);
        assert!((ppm - 100.0).abs() < 1.0, "{ppm}");
        assert!(r.iter().all(|e| (e.abs() - 0.001).abs() < 1e-4));
    }
}
