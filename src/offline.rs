//! Offline rendering with timed operations (REQ-TOOL-001). Deterministic: streamed clips are filled
//! between blocks instead of by a worker thread, and each operation is applied on its exact frame.
//!
//! Operations file, one per line (`#` starts a comment):
//!
//! ```text
//! 2.0      state player          # seconds (or 2.0s)
//! bar:8    param danger 0.7      # the head of bar 8
//! beat:30  stinger win beat
//! bar:12   go outro every:4 fade=1
//! 0        go_after outro 10     # the outro at the first allowed bar from 10
//! bar:4    part drums off fade=2 bar
//! bar:4    duck 6 1 1 now
//! 0        seek 7.5
//! 1.0      sound click           # a project sound effect
//! 2.0      project_param far 0.5
//! 2.0      bus_volume Music -6
//! 60       stop
//! ```

use std::sync::Arc;

use crate::clip::Library;
use crate::data::Timing;
use crate::engine::{self, Event, EventKind, LoadedCue, LoadedProject};

#[derive(Debug, Clone, PartialEq)]
pub enum At {
    Secs(f64),
    Beat(i64),
    Bar(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum OpKind {
    State(String),
    Param(String, f32),
    Go { section: String, at: Option<Timing>, fade: f64 },
    GoAfter { section: String, bar: i64 },
    Part { part: String, on: bool, fade: f64, at: Timing },
    Stinger(String, Timing),
    Duck { db: f32, hold: f64, release: f64, at: Timing },
    Seek(f64),
    Stop,
    Sound(String),
    ProjectParam(String, f32),
    BusVolume(String, f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub at: At,
    pub kind: OpKind,
}

pub fn parse_ops(text: &str) -> Result<Vec<Op>, String> {
    let mut ops = vec![];
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        ops.push(parse_line(line).map_err(|e| format!("line {}: {e}", i + 1))?);
    }
    Ok(ops)
}

fn parse_line(line: &str) -> Result<Op, String> {
    let mut words: Vec<&str> = line.split_whitespace().collect();
    let mut opts = vec![];
    words.retain(|w| match w.split_once('=') {
        Some((k, v)) => {
            opts.push((k.to_string(), v.to_string()));
            false
        }
        None => true,
    });
    let fade = match opts.iter().find(|(k, _)| k == "fade") {
        Some((_, v)) => v.parse::<f64>().map_err(|_| format!("bad fade {v}"))?,
        None => 0.0,
    };
    if let Some((k, _)) = opts.iter().find(|(k, _)| k != "fade") {
        return Err(format!("unknown option {k}"));
    }
    let [time, name, args @ ..] = words.as_slice() else { return Err("expected: <time> <op> ...".into()) };
    let at = if let Some(b) = time.strip_prefix("bar:") {
        At::Bar(b.parse().map_err(|_| format!("bad bar {b}"))?)
    } else if let Some(b) = time.strip_prefix("beat:") {
        At::Beat(b.parse().map_err(|_| format!("bad beat {b}"))?)
    } else {
        At::Secs(time.trim_end_matches('s').parse().map_err(|_| format!("bad time {time}"))?)
    };
    let num = |s: &str| s.parse::<f64>().map_err(|_| format!("bad number {s}"));
    let timing = |s: Option<&&str>, default: Timing| match s {
        Some(s) => Timing::parse(s).ok_or_else(|| format!("bad timing {s}")),
        None => Ok(default),
    };
    let kind = match (*name, args) {
        ("state", [s]) => OpKind::State(s.to_string()),
        ("param", [p, v]) => OpKind::Param(p.to_string(), num(v)? as f32),
        ("go", [s, rest @ ..]) if rest.len() <= 1 => OpKind::Go {
            section: s.to_string(),
            at: rest.first().map(|t| Timing::parse(t).ok_or_else(|| format!("bad timing {t}"))).transpose()?,
            fade,
        },
        ("go_after", [s, b]) => OpKind::GoAfter { section: s.to_string(), bar: num(b)? as i64 },
        ("part", [p, on, rest @ ..]) if rest.len() <= 1 => OpKind::Part {
            part: p.to_string(),
            on: match *on {
                "on" => true,
                "off" => false,
                _ => return Err(format!("part takes on or off, not {on}")),
            },
            fade,
            at: timing(rest.first(), Timing::Now)?,
        },
        ("stinger", [s, rest @ ..]) if rest.len() <= 1 => OpKind::Stinger(s.to_string(), timing(rest.first(), Timing::Now)?),
        ("duck", [db, h, r, rest @ ..]) if rest.len() <= 1 => OpKind::Duck {
            db: num(db)? as f32,
            hold: num(h)?,
            release: num(r)?,
            at: timing(rest.first(), Timing::Now)?,
        },
        ("seek", [s]) => OpKind::Seek(num(s)?),
        ("stop", []) => OpKind::Stop,
        ("sound", [s]) => OpKind::Sound(s.to_string()),
        ("project_param", [p, v]) => OpKind::ProjectParam(p.to_string(), num(v)? as f32),
        ("bus_volume", [b, db]) => OpKind::BusVolume(b.to_string(), num(db)? as f32),
        _ => return Err(format!("unknown op or wrong arguments: {name} {}", args.join(" "))),
    };
    Ok(Op { at, kind })
}

/// The result of an offline render.
pub struct Render {
    /// Interleaved stereo at the library's rate, cut where the cue ended.
    pub audio: Vec<f32>,
    pub events: Vec<Event>,
}

/// Plays `cue` from the start through `project`'s buses, applies `ops` on their frames and renders until the cue
/// ends or `max_secs` pass.
pub fn render(lib: &Library, project: &Arc<LoadedProject>, cue: &Arc<LoadedCue>, ops: &[Op], max_secs: f64) -> Result<Render, String> {
    let rate = lib.rate();
    let max = (max_secs * rate as f64).round() as u64;
    let frame_of = |at: &At| -> u64 {
        // shortcut: bar and beat times assume song time ran straight from the start (no seek before them).
        match at {
            At::Secs(s) => (s * rate as f64).round() as u64,
            At::Beat(b) => (*b as f64 * cue.frames_per_beat()).round() as u64,
            At::Bar(b) => (*b as f64 * cue.def.meter as f64 * cue.frames_per_beat()).round() as u64,
        }
    };
    let mut ops: Vec<(u64, &Op)> = ops.iter().map(|o| (frame_of(&o.at), o)).collect();
    ops.sort_by_key(|o| o.0);
    let (mut eng, mut ctl) = engine::new(rate);
    ctl.set_project(project).map_err(|e| e.to_string())?;
    let id = ctl.play(cue).map_err(|e| e.to_string())?;
    let mut audio = vec![];
    let mut events = vec![];
    let mut buf = vec![0.0; engine::MAX_BLOCK * 2];
    let mut next = 0;
    let mut pos = 0u64;
    let mut ended = None;
    while pos < max && ended.is_none() {
        while next < ops.len() && ops[next].0 <= pos {
            apply(&mut ctl, id, &ops[next].1.kind).map_err(|e| format!("{:?}: {e}", ops[next].1.at))?;
            next += 1;
        }
        let until = ops.get(next).map_or(max, |o| o.0).min(max);
        let n = ((until - pos) as usize).min(engine::MAX_BLOCK);
        lib.pump();
        eng.render(&mut buf[..n * 2]);
        audio.extend_from_slice(&buf[..n * 2]);
        pos += n as u64;
        for e in ctl.poll() {
            if e.kind == EventKind::Ended {
                ended = Some(e.frame);
            }
            events.push(e);
        }
    }
    if let Some(f) = ended {
        audio.truncate(f as usize * 2);
    }
    Ok(Render { audio, events })
}

/// Applies one op to player `id` now (its time is the caller's business).
pub fn apply(ctl: &mut engine::Controller, id: u32, op: &OpKind) -> Result<(), engine::Error> {
    match op {
        OpKind::State(s) => ctl.set_state(id, s),
        OpKind::Param(p, v) => ctl.set_param(id, p, *v),
        OpKind::Go { section, at, fade } => ctl.go(id, section, *at, *fade),
        OpKind::GoAfter { section, bar } => ctl.go_after(id, section, *bar, None),
        OpKind::Part { part, on, fade, at } => ctl.set_part(id, part, *on, *fade, *at),
        OpKind::Stinger(s, at) => ctl.stinger(id, s, *at),
        OpKind::Duck { db, hold, release, at } => ctl.duck(id, *db, *hold, *release, *at),
        OpKind::Seek(s) => ctl.seek(id, *s),
        OpKind::Stop => ctl.stop(id),
        OpKind::Sound(s) => ctl.play_sound(s).map(|_| ()),
        OpKind::ProjectParam(p, v) => ctl.set_project_param(p, *v),
        OpKind::BusVolume(b, db) => ctl.set_bus_volume(b, *db),
    }
}

/// Writes interleaved stereo as a 32-bit float WAV.
pub fn write_wav(path: &std::path::Path, rate: u32, audio: &[f32]) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for s in audio {
        w.write_sample(*s).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ops() {
        let ops = parse_ops("# x\n2.5s state player\nbar:8 go outro every:4 fade=1\nbeat:3 part drums off bar\n").unwrap();
        assert_eq!(ops[0], Op { at: At::Secs(2.5), kind: OpKind::State("player".into()) });
        assert_eq!(ops[1].kind, OpKind::Go { section: "outro".into(), at: Some(Timing::Every(4)), fade: 1.0 });
        assert_eq!(ops[2], Op { at: At::Beat(3), kind: OpKind::Part { part: "drums".into(), on: false, fade: 0.0, at: Timing::Bar } });
        assert!(parse_ops("1 go").unwrap_err().starts_with("line 1"));
    }
}
