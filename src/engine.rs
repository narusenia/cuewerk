//! The mixer and the music players (REQ-CORE-001, REQ-CORE-005, REQ-MUSIC-001..006).
//!
//! `Engine` lives on the audio thread and only fills buffers; `Controller` lives on the game thread,
//! sends commands through a lock-free queue and receives timestamped events back (ADR-0009).
//! Time is the number of frames the engine has rendered. Everything that happens inside a cue lands on
//! an exact frame: the render splits each block at section ends, scheduled changes and beats.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::clip::{Clip, Library};
use crate::clock::{Clock, Stamp};
use crate::data::{self, Cue, LoadError, Target, Timing};

/// Frames rendered per inner block; host buffers of any size are split into these.
pub const MAX_BLOCK: usize = 1024;
const SCHED_CAP: usize = 64;
const STINGER_CAP: usize = 16;
/// Section and part lengths may miss whole bars by this much (rhythema used the same 2 ms).
const BAR_TOLERANCE_SECS: f64 = 0.002;

/// A cue with its sound files opened at the engine's rate.
pub struct LoadedCue {
    pub def: Cue,
    rate: u32,
    /// Frames per beat.
    spb: f64,
    sections: Vec<LoadedSection>,
    stingers: Vec<(Clip, f32)>,
    /// Parts named by some state's `parts=`; a state switches these and leaves the others alone.
    governed: Vec<bool>,
}

struct LoadedSection {
    len: u64,
    beats: u64,
    files: Vec<(usize, Clip, f32)>,
}

impl LoadedCue {
    pub fn frames_per_beat(&self) -> f64 {
        self.spb
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// Section length in frames.
    pub fn section_frames(&self, section: usize) -> u64 {
        self.sections[section].len
    }
}

/// Opens a cue's files and checks that sections are whole bars and their parts the same length.
pub fn load(lib: &Library, cue: &Cue, file: &Path) -> Result<Arc<LoadedCue>, LoadError> {
    let err = |message: String| LoadError { file: file.to_path_buf(), line: 0, message };
    let rate = lib.rate();
    let spb = rate as f64 * 60.0 / cue.bpm;
    let tol = BAR_TOLERANCE_SECS * rate as f64;
    let open = |p: &Path| lib.open(p).map_err(&err);
    let mut sections = vec![];
    for s in &cue.sections {
        let mut files = vec![];
        for f in &s.files {
            files.push((f.part, open(&f.file)?, db_to_lin(f.gain_db)));
        }
        let len = files[0].1.frames();
        if files.iter().any(|f| (f.1.frames() as f64 - len as f64).abs() > tol) {
            return Err(err(format!("section \"{}\": parts differ in length", s.name)));
        }
        let bar = spb * cue.meter as f64;
        let bars = (len as f64 / bar).round();
        if (len as f64 - bars * bar).abs() > tol || bars < 1.0 {
            return Err(err(format!(
                "section \"{}\": {:.3} s is not a whole number of bars at {} BPM",
                s.name,
                len as f64 / rate as f64,
                cue.bpm
            )));
        }
        sections.push(LoadedSection { len, beats: bars as u64 * cue.meter as u64, files });
    }
    let mut stingers = vec![];
    for s in &cue.stingers {
        stingers.push((open(&s.file)?, db_to_lin(s.gain_db)));
    }
    let mut governed = vec![false; cue.parts.len()];
    for st in &cue.states {
        for &p in st.parts.iter().flatten() {
            governed[p] = true;
        }
    }
    Ok(Arc::new(LoadedCue { def: cue.clone(), rate, spb, sections, stingers, governed }))
}

/// Reads a KDL file and loads every cue in it (REQ-DATA-002: no build step).
pub fn load_file(lib: &Library, path: &Path) -> Result<Vec<Arc<LoadedCue>>, LoadError> {
    data::read_file(path)?.iter().map(|c| load(lib, c, path)).collect()
}

pub fn db_to_lin(db: f32) -> f32 {
    if db <= -80.0 { 0.0 } else { 10f32.powf(db / 20.0) }
}

pub type PlayerId = u32;

/// Something that happened on the audio thread, stamped with the engine frame and the song frame it happened at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub player: PlayerId,
    /// Engine frame (frames rendered since the engine started).
    pub frame: u64,
    /// Song frame (frames since the cue started, continuous across loops and sections).
    pub song: u64,
    pub kind: EventKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EventKind {
    /// A beat, counted from 0 at the cue start and on across loops and sections.
    Beat(i64),
    Bar(i64),
    /// A section started.
    Section(usize),
    Marker { section: usize, marker: usize },
    /// A section switch was scheduled for `frame` (the head of `bar`).
    Scheduled { section: usize, bar: i64 },
    /// An `at_bar` call came due.
    Due(u64),
    Ended,
}

enum Command {
    Play(Box<Player>),
    Stop(PlayerId),
    State(PlayerId, usize),
    Param(PlayerId, usize, f32),
    Go { id: PlayerId, section: usize, at: Option<Timing>, fade_beats: f64, after_bar: Option<i64> },
    Part { id: PlayerId, part: usize, on: bool, fade_beats: f64, at: Timing },
    AtBar(PlayerId, i64, u64),
    Duck { id: PlayerId, db: f32, hold_beats: f64, release_beats: f64, at: Timing },
    Stinger(PlayerId, usize, Timing),
    Seek(PlayerId, u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    UnknownPlayer(PlayerId),
    Unknown { kind: &'static str, name: String, cue: String },
    QueueFull,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::UnknownPlayer(p) => write!(f, "no player {p}"),
            Error::Unknown { kind, name, cue } => write!(f, "cue \"{cue}\" has no {kind} \"{name}\""),
            Error::QueueFull => write!(f, "command queue is full"),
        }
    }
}

impl std::error::Error for Error {}

/// Creates the audio-thread engine and its game-thread controller.
pub fn new(rate: u32) -> (Engine, Controller) {
    let (cmd_tx, cmd_rx) = RingBuffer::new(256);
    let (ev_tx, ev_rx) = RingBuffer::new(4096);
    let (trash_tx, trash_rx) = RingBuffer::new(64);
    let stamp = Arc::new(Stamp::new());
    let engine = Engine {
        frame: 0,
        commands: cmd_rx,
        events: ev_tx,
        trash: trash_tx,
        players: Vec::with_capacity(32),
        stamp: Arc::clone(&stamp),
    };
    let ctl = Controller {
        commands: cmd_tx,
        events: ev_rx,
        trash: trash_rx,
        next_id: 1,
        cues: HashMap::new(),
        clock: Clock::new(rate, stamp),
    };
    (engine, ctl)
}

pub struct Engine {
    frame: u64,
    commands: Consumer<Command>,
    events: Producer<Event>,
    trash: Producer<Box<Player>>,
    #[allow(clippy::vec_box)] // players arrive boxed through the command queue and are not moved again
    players: Vec<Box<Player>>,
    stamp: Arc<Stamp>,
}

impl Engine {
    /// Frames rendered so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Fills `out` (interleaved stereo) with the next frames. Real-time safe: no allocation, no locks.
    pub fn render(&mut self, out: &mut [f32]) {
        let start = self.frame;
        self.stamp.store(start, start + out.len() as u64 / 2, Instant::now());
        while let Ok(cmd) = self.commands.pop() {
            self.apply(cmd);
        }
        for chunk in out.chunks_mut(MAX_BLOCK * 2) {
            chunk.fill(0.0);
            let mut i = 0;
            while i < self.players.len() {
                let p = &mut self.players[i];
                p.render(chunk, self.frame, &mut self.events);
                if p.ended {
                    let dead = self.players.swap_remove(i);
                    // shortcut: drops on the audio thread if the game stops polling for 64 ended players.
                    let _ = self.trash.push(dead);
                } else {
                    i += 1;
                }
            }
            self.frame += chunk.len() as u64 / 2;
        }
    }

    fn apply(&mut self, cmd: Command) {
        let id = match &cmd {
            Command::Play(_) => 0,
            Command::Stop(id) | Command::State(id, _) | Command::Param(id, ..) | Command::AtBar(id, ..) => *id,
            Command::Stinger(id, ..) | Command::Seek(id, _) => *id,
            Command::Go { id, .. } | Command::Part { id, .. } | Command::Duck { id, .. } => *id,
        };
        if let Command::Play(p) = cmd {
            // shortcut: pushing past the preallocated 32 players allocates; raise the capacity if games need more.
            self.players.push(p);
            return;
        }
        let frame = self.frame;
        let Some(p) = self.players.iter_mut().find(|p| p.id == id) else { return };
        let ev = &mut self.events;
        match cmd {
            Command::Play(_) => unreachable!(),
            Command::Stop(_) => {
                p.ended = true;
                p.emit(ev, frame, p.pos, EventKind::Ended);
            }
            Command::State(_, s) => p.set_state(s, frame, ev),
            Command::Param(_, i, v) => p.set_param(i, v),
            Command::Go { section, at, fade_beats, after_bar, .. } => p.go(section, at, fade_beats, after_bar, frame, ev),
            Command::Part { part, on, fade_beats, at, .. } => p.set_part(part, on, fade_beats, at),
            Command::AtBar(_, bar, token) => p.at_bar(bar, token, frame, ev),
            Command::Duck { db, hold_beats, release_beats, at, .. } => {
                let t = p.target(at).0;
                let d = Duck {
                    db,
                    hold: (hold_beats * p.cue.spb).round() as u64,
                    release: (release_beats * p.cue.spb).round() as u64,
                };
                p.schedule(t, Action::Duck(d));
            }
            Command::Stinger(_, s, at) => {
                let t = p.target(at).0;
                p.schedule(t, Action::Stinger(s));
            }
            Command::Seek(_, song) => p.seek(song),
        }
    }
}

/// The game side: loads nothing itself, sends commands and reads events and the clock.
pub struct Controller {
    commands: Producer<Command>,
    events: Consumer<Event>,
    trash: Consumer<Box<Player>>,
    next_id: PlayerId,
    cues: HashMap<PlayerId, Arc<LoadedCue>>,
    pub clock: Clock,
}

impl Controller {
    fn send(&mut self, cmd: Command) -> Result<(), Error> {
        self.commands.push(cmd).map_err(|_| Error::QueueFull)
    }

    fn cue(&self, id: PlayerId) -> Result<&Arc<LoadedCue>, Error> {
        self.cues.get(&id).ok_or(Error::UnknownPlayer(id))
    }

    fn lookup(&self, id: PlayerId, kind: &'static str, name: &str, f: impl Fn(&Cue, &str) -> Option<usize>) -> Result<usize, Error> {
        let c = self.cue(id)?;
        f(&c.def, name).ok_or_else(|| Error::Unknown { kind, name: name.into(), cue: c.def.name.clone() })
    }

    /// Starts a cue from its first section on the next rendered block.
    pub fn play(&mut self, cue: &Arc<LoadedCue>) -> Result<PlayerId, Error> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(Command::Play(Box::new(Player::new(id, Arc::clone(cue)))))?;
        self.cues.insert(id, Arc::clone(cue));
        Ok(id)
    }

    pub fn stop(&mut self, id: PlayerId) -> Result<(), Error> {
        self.cue(id)?;
        self.send(Command::Stop(id))
    }

    /// Switches to a state from the cue's data: its parts at its timing, its section at the section's exit (ADR-0005).
    pub fn set_state(&mut self, id: PlayerId, state: &str) -> Result<(), Error> {
        let s = self.lookup(id, "state", state, Cue::state)?;
        self.send(Command::State(id, s))
    }

    pub fn set_param(&mut self, id: PlayerId, param: &str, value: f32) -> Result<(), Error> {
        let p = self.lookup(id, "param", param, Cue::param)?;
        self.send(Command::Param(id, p, value.clamp(0.0, 1.0)))
    }

    /// Moves to a section at `at` (default: the playing section's exit timing), crossfading over `fade_beats`.
    pub fn go(&mut self, id: PlayerId, section: &str, at: Option<Timing>, fade_beats: f64) -> Result<(), Error> {
        let s = self.lookup(id, "section", section, Cue::section)?;
        self.send(Command::Go { id, section: s, at, fade_beats, after_bar: None })
    }

    /// Like rhythema's `play_outro`: moves to `section` at the first allowed boundary at or after `earliest_bar`.
    /// The chosen bar arrives as `EventKind::Scheduled`.
    pub fn go_after(&mut self, id: PlayerId, section: &str, earliest_bar: i64, at: Option<Timing>) -> Result<(), Error> {
        let s = self.lookup(id, "section", section, Cue::section)?;
        self.send(Command::Go { id, section: s, at, fade_beats: 0.0, after_bar: Some(earliest_bar) })
    }

    /// Fades a part on or off over `fade_beats`, starting at `at`.
    pub fn set_part(&mut self, id: PlayerId, part: &str, on: bool, fade_beats: f64, at: Timing) -> Result<(), Error> {
        let p = self.lookup(id, "part", part, Cue::part)?;
        self.send(Command::Part { id, part: p, on, fade_beats, at })
    }

    /// Sends `EventKind::Due(token)` at the head of `bar` (at once when it has passed).
    pub fn at_bar(&mut self, id: PlayerId, bar: i64, token: u64) -> Result<(), Error> {
        self.cue(id)?;
        self.send(Command::AtBar(id, bar, token))
    }

    /// Drops the cue's music by `db` at `at`, holds for `hold_beats`, then recovers over `release_beats` (rhythema ADR-0019).
    /// Stingers are not ducked.
    pub fn duck(&mut self, id: PlayerId, db: f32, hold_beats: f64, release_beats: f64, at: Timing) -> Result<(), Error> {
        self.cue(id)?;
        self.send(Command::Duck { id, db, hold_beats, release_beats, at })
    }

    pub fn stinger(&mut self, id: PlayerId, stinger: &str, at: Timing) -> Result<(), Error> {
        let s = self.lookup(id, "stinger", stinger, Cue::stinger)?;
        self.send(Command::Stinger(id, s, at))
    }

    /// Jumps to `secs` of song time along the default path (first section, then each `next`), like rhythema's `skip_to`.
    pub fn seek(&mut self, id: PlayerId, secs: f64) -> Result<(), Error> {
        let c = self.cue(id)?;
        let frame = (secs.max(0.0) * c.rate as f64).round() as u64;
        self.send(Command::Seek(id, frame))
    }

    /// Takes the events the audio thread has sent since the last call, and frees ended players.
    pub fn poll(&mut self) -> Vec<Event> {
        while self.trash.pop().is_ok() {}
        let mut out = Vec::with_capacity(self.events.slots());
        while let Ok(e) = self.events.pop() {
            if e.kind == EventKind::Ended {
                self.cues.remove(&e.player);
            }
            self.clock.anchor(e.player, e.frame, e.song);
            out.push(e);
        }
        out
    }
}

#[derive(Clone, Copy)]
struct Inst {
    section: usize,
    /// Song frame where the section's frame 0 sits.
    start: u64,
    fade: Option<Fade>,
}

#[derive(Clone, Copy)]
struct Fade {
    start: u64,
    len: u64,
    rising: bool,
}

impl Fade {
    fn gain(&self, f: u64) -> f32 {
        let t = (f.saturating_sub(self.start) as f32 / self.len as f32).min(1.0);
        if self.rising { t } else { 1.0 - t }
    }
}

/// A linear ramp of a part's gain.
#[derive(Clone, Copy)]
struct Ramp {
    from: f32,
    to: f32,
    start: u64,
    len: u64,
}

impl Ramp {
    fn at(&self, f: u64) -> f32 {
        if f >= self.start + self.len {
            self.to
        } else if f <= self.start {
            self.from
        } else {
            self.from + (self.to - self.from) * (f - self.start) as f32 / self.len as f32
        }
    }
}

#[derive(Clone, Copy)]
struct Duck {
    db: f32,
    hold: u64,
    release: u64,
}

#[derive(Clone, Copy)]
enum Action {
    Part { part: usize, on: bool, len: u64 },
    Duck(Duck),
    Stinger(usize),
}

struct StingerVoice {
    idx: usize,
    start: u64,
}

struct Player {
    id: PlayerId,
    cue: Arc<LoadedCue>,
    pos: u64,
    started: bool,
    ended: bool,
    cur: Inst,
    out: Option<Inst>,
    /// Global beat at `cur.start`.
    base: i64,
    /// Next beat of `cur` to signal, counted within the section.
    next_beat: u64,
    part: Vec<Ramp>,
    param_values: Vec<f32>,
    param_gain: Vec<f32>,
    lowpass: Option<Biquad>,
    sched: Vec<(u64, Action)>,
    go: Option<(usize, u64, u64)>,
    deferred_go: Option<(usize, Option<Timing>, i64)>,
    at_bars: Vec<(i64, u64)>,
    duck: Option<(u64, Duck)>,
    stingers: Vec<StingerVoice>,
    read: Vec<f32>,
    mix: Vec<f32>,
}

impl Player {
    fn new(id: PlayerId, cue: Arc<LoadedCue>) -> Player {
        let parts = cue.def.parts.len();
        let has_lowpass = cue.def.params.iter().flat_map(|p| &p.targets).any(|t| t.target == Target::Lowpass);
        let mut p = Player {
            id,
            pos: 0,
            started: false,
            ended: false,
            cur: Inst { section: 0, start: 0, fade: None },
            out: None,
            base: 0,
            next_beat: 0,
            part: vec![Ramp { from: 1.0, to: 1.0, start: 0, len: 0 }; parts],
            param_values: cue.def.params.iter().map(|p| p.default).collect(),
            param_gain: vec![1.0; parts],
            lowpass: has_lowpass.then(|| Biquad::new(cue.rate)),
            sched: Vec::with_capacity(SCHED_CAP),
            go: None,
            deferred_go: None,
            at_bars: Vec::with_capacity(SCHED_CAP),
            duck: None,
            stingers: Vec::with_capacity(STINGER_CAP),
            read: vec![0.0; MAX_BLOCK * 2],
            mix: vec![0.0; MAX_BLOCK * 2],
            cue,
        };
        p.update_params();
        p
    }

    fn emit(&self, ev: &mut Producer<Event>, frame: u64, song: u64, kind: EventKind) {
        // shortcut: drops events when the game has not polled for 4096 of them.
        let _ = ev.push(Event { player: self.id, frame, song, kind });
    }

    fn beat_frame(&self, local_beat: u64) -> u64 {
        let s = &self.cue.sections[self.cur.section];
        if local_beat >= s.beats {
            return self.cur.start + s.len;
        }
        self.cur.start + (local_beat as f64 * self.cue.spb).round() as u64
    }

    /// The frame `t` lands on from the current position, and the global beat there.
    fn target(&self, t: Timing) -> (u64, i64) {
        let s = &self.cue.sections[self.cur.section];
        let meter = self.cue.def.meter as u64;
        let step = match t {
            Timing::Now => return (self.pos, self.base + self.next_beat as i64),
            Timing::Beat => 1,
            Timing::Bar => meter,
            Timing::Every(n) => n as u64 * meter,
            Timing::End => s.beats,
        };
        let local = self.pos - self.cur.start;
        let mut m = (local as f64 / self.cue.spb / step as f64).ceil() as u64;
        while m > 0 && self.beat_frame((m - 1) * step) >= self.pos {
            m -= 1;
        }
        while self.beat_frame(m * step) < self.pos {
            m += 1;
        }
        let k = (m * step).min(s.beats);
        (self.beat_frame(k), self.base + k as i64)
    }

    fn schedule(&mut self, frame: u64, a: Action) {
        if self.sched.len() < SCHED_CAP {
            self.sched.push((frame, a));
        }
    }

    fn set_part(&mut self, part: usize, on: bool, fade_beats: f64, at: Timing) {
        let t = self.target(at).0;
        let len = (fade_beats.max(0.0) * self.cue.spb).round() as u64;
        self.schedule(t, Action::Part { part, on, len });
    }

    fn set_state(&mut self, s: usize, frame: u64, ev: &mut Producer<Event>) {
        let cue = Arc::clone(&self.cue);
        let st = &cue.def.states[s];
        if let Some(parts) = &st.parts {
            for (p, &governed) in cue.governed.iter().enumerate() {
                if governed {
                    self.set_part(p, parts.contains(&p), st.fade_beats, st.at.unwrap_or(Timing::Bar));
                }
            }
        }
        if let Some(sec) = st.section {
            self.go(sec, st.at, st.fade_beats, None, frame, ev);
        }
    }

    fn go(&mut self, section: usize, at: Option<Timing>, fade_beats: f64, after_bar: Option<i64>, frame: u64, ev: &mut Producer<Event>) {
        let meter = self.cue.def.meter as i64;
        if let Some(bar) = after_bar
            && bar * meter >= self.base + self.next_beat as i64
        {
            // Not there yet: decide when that bar's head is reached.
            self.deferred_go = Some((section, at, bar));
            return;
        }
        let at = at.unwrap_or(self.cue.def.sections[self.cur.section].exit);
        let (t, beat) = self.target(at);
        let fade = (fade_beats.max(0.0) * self.cue.spb).round() as u64;
        self.go = Some((section, t, fade));
        self.emit(ev, frame + (t - self.pos), t, EventKind::Scheduled { section, bar: beat.div_euclid(meter) });
    }

    fn at_bar(&mut self, bar: i64, token: u64, frame: u64, ev: &mut Producer<Event>) {
        let meter = self.cue.def.meter as i64;
        // Bars up to the last one signalled are past.
        if self.started && bar * meter < self.base + self.next_beat as i64 {
            self.emit(ev, frame, self.pos, EventKind::Due(token));
        } else if self.at_bars.len() < SCHED_CAP {
            self.at_bars.push((bar, token));
        }
    }

    fn set_param(&mut self, i: usize, v: f32) {
        self.param_values[i] = v;
        self.update_params();
    }

    fn update_params(&mut self) {
        self.param_gain.fill(1.0);
        let mut cutoff = None;
        for (p, &v) in self.cue.def.params.iter().zip(&self.param_values) {
            for t in &p.targets {
                match t.target {
                    Target::Volume(part) => self.param_gain[part] *= db_to_lin(t.eval(v)),
                    Target::Lowpass => cutoff = Some(t.eval(v)),
                }
            }
        }
        if let (Some(lp), Some(c)) = (&mut self.lowpass, cutoff) {
            // shortcut: the cutoff jumps once per command; smooth it if sweeps zipper.
            lp.set_cutoff(c);
        }
    }

    /// Default-path seek: walks from the first section along `next` to song frame `song`.
    fn seek(&mut self, song: u64) {
        let (mut s, mut acc, mut beats) = (0usize, 0u64, 0i64);
        // shortcut: gives up after 100000 sections on the way (a 1-bar loop at 300 BPM is 22 hours).
        for _ in 0..100_000 {
            let sec = &self.cue.sections[s];
            if song < acc + sec.len {
                break;
            }
            match self.cue.def.sections[s].next {
                Some(n) => {
                    acc += sec.len;
                    beats += sec.beats as i64;
                    s = n;
                }
                None => break, // past the end: the cue ends on the next render

            }
        }
        self.pos = song;
        self.cur = Inst { section: s, start: acc.min(song), fade: None };
        self.out = None;
        self.base = beats;
        self.next_beat = 0;
        while self.beat_frame(self.next_beat) < song && self.next_beat < self.cue.sections[s].beats {
            self.next_beat += 1;
        }
        self.go = None;
        self.sched.clear();
    }

    fn render(&mut self, out: &mut [f32], frame0: u64, ev: &mut Producer<Event>) {
        let n = out.len() as u64 / 2;
        let p0 = self.pos;
        let end = p0 + n;
        let mut p = p0;
        while p < end {
            self.process_due(p, frame0 + (p - p0), ev);
            if self.ended {
                break;
            }
            let mut e = end.min(self.cur.start + self.cue.sections[self.cur.section].len);
            if let Some((_, t, _)) = self.go {
                e = e.min(t);
            }
            if self.next_beat < self.cue.sections[self.cur.section].beats {
                e = e.min(self.beat_frame(self.next_beat));
            }
            for &(t, _) in &self.sched {
                e = e.min(t);
            }
            debug_assert!(e > p, "everything due at {p} was applied");
            let lo = ((p - p0) * 2) as usize;
            let hi = ((e - p0) * 2) as usize;
            self.mix_range(p, e, &mut out[lo..hi]);
            p = e;
            self.pos = p;
        }
        self.pos = end;
    }

    /// Applies everything that happens at song frame `p` (engine frame `f`), in order:
    /// section end or switch, scheduled actions, then the beat.
    fn process_due(&mut self, p: u64, f: u64, ev: &mut Producer<Event>) {
        if !self.started {
            self.started = true;
            self.emit(ev, f, p, EventKind::Section(self.cur.section));
        }
        let sec_end = self.cur.start + self.cue.sections[self.cur.section].len;
        let switch = match self.go {
            Some((s, t, fade)) if t <= p => {
                self.go = None;
                Some((s, fade))
            }
            _ if p >= sec_end => match self.cue.def.sections[self.cur.section].next {
                Some(s) => Some((s, 0)),
                None => {
                    self.ended = true;
                    self.emit(ev, f, p, EventKind::Ended);
                    return;
                }
            },
            _ => None,
        };
        if let Some((s, fade)) = switch {
            // A switch made from this frame's own bar signal: that beat is already out, so the new section starts past it.
            let signalled = p < sec_end && self.next_beat > 0 && self.beat_frame(self.next_beat - 1) == p;
            let done = if p >= sec_end { self.cue.sections[self.cur.section].beats } else { self.next_beat - signalled as u64 };
            self.base += done as i64;
            self.out = (fade > 0).then_some(Inst { fade: Some(Fade { start: p, len: fade, rising: false }), ..self.cur });
            self.cur = Inst { section: s, start: p, fade: (fade > 0).then_some(Fade { start: p, len: fade, rising: true }) };
            self.next_beat = signalled as u64;
            self.emit(ev, f, p, EventKind::Section(s));
        }
        let mut i = 0;
        while i < self.sched.len() {
            if self.sched[i].0 <= p {
                let (_, a) = self.sched.swap_remove(i);
                match a {
                    Action::Part { part, on, len } => {
                        let from = self.part[part].at(p);
                        self.part[part] = Ramp { from, to: if on { 1.0 } else { 0.0 }, start: p, len };
                    }
                    Action::Duck(d) => self.duck = Some((p, d)),
                    Action::Stinger(idx) => {
                        if self.stingers.len() < STINGER_CAP {
                            self.stingers.push(StingerVoice { idx, start: p });
                        }
                    }
                }
            } else {
                i += 1;
            }
        }
        if self.next_beat < self.cue.sections[self.cur.section].beats && self.beat_frame(self.next_beat) == p {
            let k = self.next_beat;
            self.next_beat += 1;
            let beat = self.base + k as i64;
            self.emit(ev, f, p, EventKind::Beat(beat));
            let meter = self.cue.def.meter as u64;
            if k.is_multiple_of(meter) {
                let bar = beat.div_euclid(meter as i64);
                self.emit(ev, f, p, EventKind::Bar(bar));
                let sec = self.cur.section;
                for (mi, m) in self.cue.def.sections[sec].markers.iter().enumerate() {
                    if m.bar as u64 * meter == k {
                        self.emit(ev, f, p, EventKind::Marker { section: sec, marker: mi });
                    }
                }
                let mut j = 0;
                while j < self.at_bars.len() {
                    if self.at_bars[j].0 <= bar {
                        let (_, token) = self.at_bars.swap_remove(j);
                        self.emit(ev, f, p, EventKind::Due(token));
                    } else {
                        j += 1;
                    }
                }
                if let Some((s, at, b)) = self.deferred_go
                    && b <= bar
                {
                    self.deferred_go = None;
                    self.go(s, at, 0.0, None, f, ev);
                    // The boundary may be this very frame.
                    if matches!(self.go, Some((_, t, _)) if t <= p) {
                        self.process_due(p, f, ev);
                    }
                }
            }
        }
    }

    fn mix_range(&mut self, p: u64, e: u64, out: &mut [f32]) {
        let n = (e - p) as usize;
        let mix = &mut self.mix[..n * 2];
        mix.fill(0.0);
        for inst in [Some(self.cur), self.out].into_iter().flatten() {
            let sec = &self.cue.sections[inst.section];
            if p - inst.start >= sec.len && inst.fade.is_some_and(|f| !f.rising) {
                continue;
            }
            for (part, clip, gain) in &sec.files {
                let read = &mut self.read[..n * 2];
                clip.read(p - inst.start, read);
                let ramp = self.part[*part];
                let g = gain * self.param_gain[*part];
                for (i, fr) in read.as_chunks::<2>().0.iter().enumerate() {
                    let f = p + i as u64;
                    let gg = g * ramp.at(f) * inst.fade.map_or(1.0, |fd| fd.gain(f));
                    mix[i * 2] += fr[0] * gg;
                    mix[i * 2 + 1] += fr[1] * gg;
                }
            }
        }
        if let Some(o) = self.out
            && let Some(fd) = o.fade
            && p >= fd.start + fd.len
        {
            self.out = None;
        }
        if let Some(c) = self.cur.fade
            && p >= c.start + c.len
        {
            self.cur.fade = None;
        }
        if let Some(lp) = &mut self.lowpass {
            lp.process(mix);
        }
        if let Some((start, d)) = self.duck {
            for (i, fr) in mix.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let t = p + i as u64 - start;
                let db = if t < d.hold {
                    -d.db
                } else if t < d.hold + d.release {
                    -d.db * (1.0 - (t - d.hold) as f32 / d.release as f32)
                } else {
                    0.0
                };
                let g = db_to_lin(db);
                fr[0] *= g;
                fr[1] *= g;
            }
            if p + n as u64 - start >= d.hold + d.release {
                self.duck = None;
            }
        }
        for (o, m) in out.iter_mut().zip(mix.iter()) {
            *o += m;
        }
        let mut i = 0;
        while i < self.stingers.len() {
            let v = &self.stingers[i];
            let (clip, gain) = &self.cue.stingers[v.idx];
            let read = &mut self.read[..n * 2];
            clip.read(p - v.start, read);
            for (o, s) in out.iter_mut().zip(read.iter()) {
                *o += s * gain;
            }
            if e - v.start >= clip.frames() {
                self.stingers.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }
}

/// RBJ low-pass, stereo.
struct Biquad {
    rate: f32,
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
}

impl Biquad {
    fn new(rate: u32) -> Biquad {
        let mut b = Biquad { rate: rate as f32, b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z: [[0.0; 2]; 2] };
        b.set_cutoff(rate as f32 / 2.0);
        b
    }

    fn set_cutoff(&mut self, hz: f32) {
        let hz = hz.clamp(10.0, self.rate * 0.49);
        let w = std::f32::consts::TAU * hz / self.rate;
        let alpha = w.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos) / a0;
        self.b = [b1 / 2.0, b1, b1 / 2.0];
        self.a = [-2.0 * cos / a0, (1.0 - alpha) / a0];
    }

    fn process(&mut self, buf: &mut [f32]) {
        for fr in buf.as_chunks_mut::<2>().0 {
            for (c, x) in fr.iter_mut().enumerate() {
                let z = &mut self.z[c];
                let y = self.b[0] * *x + z[0];
                z[0] = self.b[1] * *x - self.a[0] * y + z[1];
                z[1] = self.b[2] * *x - self.a[1] * y;
                *x = y;
            }
        }
    }
}
