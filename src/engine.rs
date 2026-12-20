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
use crate::data::{self, Cue, Effect, LoadError, Project, Target, Timing};
use crate::fx::{Bitcrush, Compressor, Delay, Distortion, Filter, Limiter, Modulation, Reverb, SpectrumTap};
pub use crate::fx::db_to_lin;

/// Frames rendered per inner block; host buffers of any size are split into these.
pub const MAX_BLOCK: usize = 1024;
const SCHED_CAP: usize = 64;
const STINGER_CAP: usize = 16;
/// Scatter one-shots playing at once in one player; more are skipped.
const SCATTER_CAP: usize = 32;
const VOICE_CAP: usize = 64;
/// Section and part lengths may miss whole bars by this much.
const BAR_TOLERANCE_SECS: f64 = 0.002;

/// A cue with its sound files opened at the engine's rate.
pub struct LoadedCue {
    pub def: Cue,
    rate: u32,
    /// Frames per beat.
    spb: f64,
    sections: Vec<LoadedSection>,
    /// Clip, gain and the bus named on the stinger (`None`: the cue's bus).
    stingers: Vec<(Clip, f32, Option<usize>)>,
    /// Parts named by some state's `parts=`; a state switches these and leaves the others alone.
    governed: Vec<bool>,
    /// Ambience beds: part, clip, gain.
    beds: Vec<(usize, Clip, f32)>,
    scatters: Vec<LoadedScatter>,
}

struct LoadedScatter {
    /// In-memory stereo frames of each file.
    clips: Vec<Arc<[f32]>>,
    /// Interval in frames.
    interval: (f64, f64),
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
    if cue.ambience {
        // One silent, endless second: time runs and states apply; the beds and scatters make the sound.
        sections.push(LoadedSection { len: rate as u64, beats: 1, files: vec![] });
    }
    for s in cue.sections.iter().filter(|_| !cue.ambience) {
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
        stingers.push((open(&s.file)?, db_to_lin(s.gain_db), s.bus));
    }
    let mut governed = vec![false; cue.parts.len()];
    for st in &cue.states {
        for &p in st.parts.iter().flatten() {
            governed[p] = true;
        }
    }
    let mut beds = vec![];
    for b in &cue.beds {
        let clip = open(&b.file)?;
        if clip.frames() == 0 {
            return Err(err(format!("{}: empty", b.file.display())));
        }
        beds.push((b.part, clip, db_to_lin(b.gain_db)));
    }
    let mut scatters = vec![];
    for s in &cue.scatters {
        let mut clips = vec![];
        for f in &s.files {
            match open(f)? {
                Clip::Memory(d) if !d.is_empty() => clips.push(d),
                Clip::Memory(_) => return Err(err(format!("{}: empty", f.display()))),
                Clip::Stream(_) => return Err(err(format!("{}: too long for a scatter (it must load into memory)", f.display()))),
            }
        }
        scatters.push(LoadedScatter { clips, interval: (s.interval.0 * rate as f64, s.interval.1 * rate as f64) });
    }
    Ok(Arc::new(LoadedCue { def: cue.clone(), rate, spb, sections, stingers, governed, beds, scatters }))
}

/// Reads a KDL file and loads every cue in it (REQ-DATA-002: no build step).
pub fn load_file(lib: &Library, path: &Path) -> Result<Vec<Arc<LoadedCue>>, LoadError> {
    Ok(load_project(lib, path)?.cues.clone())
}

/// A project file with its cues and sound effects opened (REQ-DATA-002, REQ-CORE-003).
pub struct LoadedProject {
    pub def: Project,
    pub cues: Vec<Arc<LoadedCue>>,
    /// Each sound's files and its gain.
    sounds: Vec<(Vec<Clip>, f32)>,
    rate: u32,
}

impl LoadedProject {
    pub fn cue(&self, name: &str) -> Option<&Arc<LoadedCue>> {
        self.cues.iter().find(|c| c.def.name == name)
    }
}

pub fn load_project(lib: &Library, path: &Path) -> Result<Arc<LoadedProject>, LoadError> {
    let def = if path.extension().is_some_and(|e| e == crate::pack::EXTENSION) {
        // A pack reads like the KDL file's folder: its files resolve to paths under the pack (ADR-0016).
        let err = |message: String| LoadError { file: path.to_path_buf(), line: 0, message };
        let pack = lib.mount(path).map_err(err)?;
        let kdl = path.join(crate::pack::PROJECT);
        let src = crate::pack::Pack::read(&pack, &kdl).map_err(err)?;
        data::parse(&String::from_utf8(src).map_err(|e| err(e.to_string()))?, &kdl)?
    } else {
        data::read_file(path)?
    };
    let cues = def.cues.iter().map(|c| load(lib, c, path)).collect::<Result<_, _>>()?;
    let mut sounds = vec![];
    for s in &def.sounds {
        let err = |message: String| LoadError { file: path.to_path_buf(), line: 0, message };
        let mut clips = vec![];
        for f in &s.files {
            let clip = lib.open(f).map_err(err)?;
            if s.pitch != (0.0, 0.0) && matches!(clip, Clip::Stream(_)) {
                return Err(err(format!("{}: too long to pitch (it must load into memory)", f.display())));
            }
            if s.looped && clip.frames() == 0 {
                return Err(err(format!("{}: empty", f.display())));
            }
            clips.push(clip);
        }
        sounds.push((clips, db_to_lin(s.gain_db)));
    }
    Ok(Arc::new(LoadedProject { def, cues, sounds, rate: lib.rate() }))
}

/// The bus graph on the audio thread: per-bus buffers and effects, mixed in dependency order.
struct Mixer {
    project: Arc<LoadedProject>,
    bufs: Vec<Vec<f32>>,
    buses: Vec<BusState>,
    order: Vec<usize>,
    master: usize,
    key: Vec<f32>,
    voices: Vec<Voice>,
    /// From a previous project's sound indexes to this one's, by name (built on the game thread).
    carry: Vec<Option<usize>>,
    /// Per sound: what its variations have played so far.
    picks: Vec<Picks>,
    param_values: Vec<f32>,
    /// Listener position and right-hand direction, for positioned sounds.
    listener: ([f32; 3], [f32; 3]),
}

/// How a sound's next file, gain and pitch are drawn (audio thread; preallocated).
struct Picks {
    rng: Rng,
    /// The last file played, `usize::MAX` before the first.
    last: usize,
    /// Shuffle: this round's order and where in it.
    bag: Vec<usize>,
    at: usize,
}

impl Picks {
    fn next(&mut self, order: data::Order) -> usize {
        let n = self.bag.len();
        let k = match order {
            _ if n == 1 => 0,
            data::Order::Sequence => self.last.wrapping_add(1) % n,
            data::Order::Random => {
                // Any but the last: draw from the others and step over it.
                let m = if self.last < n { n - 1 } else { n };
                let k = ((self.rng.next() * m as f64) as usize).min(m - 1);
                if self.last < n && k >= self.last { k + 1 } else { k }
            }
            data::Order::Shuffle => {
                if self.at == 0 {
                    for i in (1..n).rev() {
                        let j = ((self.rng.next() * (i + 1) as f64) as usize).min(i);
                        self.bag.swap(i, j);
                    }
                    if self.bag[0] == self.last {
                        self.bag.swap(0, n - 1);
                    }
                }
                let k = self.bag[self.at];
                self.at = (self.at + 1) % n;
                k
            }
        };
        self.last = k;
        k
    }
}

/// A playing sound effect.
struct Voice {
    /// From `play_sound` or `play_sound_at`, for moving and stopping it.
    id: u32,
    /// Frames left of a fade-out from `stop_sound`, and its length; (0, 0) while playing on.
    fade: (u32, u32),
    sound: usize,
    /// Which of the sound's files, its drawn gain and its playback rate (from the drawn pitch).
    clip: usize,
    gain: f32,
    ratio: f64,
    /// Frames played (at the output rate).
    frame: u64,
    lr: [f32; 2],
    /// World position for positioned sounds: the pan and fade follow it and the listener (REQ-AMB-005).
    at: Option<[f32; 3]>,
}

struct BusState {
    volume: f32,
    param_gain: f32,
    send: Option<usize>,
    fx: Vec<Fx>,
}

enum Fx {
    Comp(Compressor, Option<usize>),
    Filter(Filter),
    Delay(Delay),
    Dist(Distortion),
    Crush(Bitcrush),
    Mod(Modulation),
    Rev(Reverb),
    Lim(Limiter),
    Tap(Arc<SpectrumTap>),
}

impl Mixer {
    /// Game thread: builds every buffer and effect; also returns the spectrum taps by bus.
    fn build(project: &Arc<LoadedProject>) -> (Box<Mixer>, Vec<(usize, Arc<SpectrumTap>)>) {
        let rate = project.rate;
        let def = &project.def;
        let mut taps = vec![];
        let buses = def
            .buses
            .iter()
            .enumerate()
            .map(|(i, b)| BusState {
                volume: db_to_lin(b.volume_db),
                param_gain: 1.0,
                send: b.send,
                fx: b
                    .effects
                    .iter()
                    .map(|e| match *e {
                        Effect::Compressor { sidechain, threshold_db, ratio, attack_ms, release_ms } => {
                            Fx::Comp(Compressor::new(rate, threshold_db, ratio, attack_ms, release_ms), sidechain)
                        }
                        Effect::Filter { kind, freq_hz, gain_db, q } => Fx::Filter(Filter::new(rate, kind, freq_hz, gain_db, q)),
                        Effect::Delay { time_ms, feedback, wet, dry } => Fx::Delay(Delay::new(rate, time_ms, feedback, wet, dry)),
                        Effect::Distortion { drive_db, mix } => Fx::Dist(Distortion::new(drive_db, mix)),
                        Effect::Bitcrush { bits, rate_hz, mix } => Fx::Crush(Bitcrush::new(rate, bits, rate_hz, mix)),
                        Effect::Chorus { rate_hz, depth_ms, mix } => Fx::Mod(Modulation::chorus(rate, rate_hz, depth_ms, mix)),
                        Effect::Flanger { rate_hz, depth_ms, feedback, mix } => {
                            Fx::Mod(Modulation::flanger(rate, rate_hz, depth_ms, feedback, mix))
                        }
                        Effect::Reverb { room, damping, wet, dry } => Fx::Rev(Reverb::new(rate, room, damping, wet, dry)),
                        Effect::Limiter { ceiling_db } => Fx::Lim(Limiter::new(rate, ceiling_db)),
                        Effect::Spectrum => {
                            let t = Arc::new(SpectrumTap::new(rate));
                            taps.push((i, Arc::clone(&t)));
                            Fx::Tap(t)
                        }
                    })
                    .collect(),
            })
            .collect();
        let mut m = Mixer {
            project: Arc::clone(project),
            bufs: vec![vec![0.0; MAX_BLOCK * 2]; def.buses.len()],
            buses,
            order: data::bus_order(def).expect("checked when the file was read"),
            master: def.master(),
            key: vec![0.0; MAX_BLOCK * 2],
            voices: Vec::with_capacity(VOICE_CAP),
            carry: vec![],
            picks: def
                .sounds
                .iter()
                .map(|s| Picks { rng: Rng::new(s.seed.unwrap_or_else(random_seed)), last: usize::MAX, bag: (0..s.files.len()).collect(), at: 0 })
                .collect(),
            listener: ([0.0; 3], [1.0, 0.0, 0.0]),
            param_values: def.params.iter().map(|p| p.default).collect(),
        };
        m.update_params();
        (Box::new(m), taps)
    }

    fn update_params(&mut self) {
        for b in &mut self.buses {
            b.param_gain = 1.0;
        }
        for (p, &v) in self.project.def.params.iter().zip(&self.param_values) {
            for (target, curve) in &p.targets {
                let y = data::eval_curve(curve, v);
                match *target {
                    data::BusTarget::Volume(b) => self.buses[b].param_gain *= db_to_lin(y),
                    data::BusTarget::Effect { bus, fx, value } => match (&mut self.buses[bus].fx[fx], value) {
                        (Fx::Filter(f), "cutoff" | "freq") => f.glide_to(y),
                        (Fx::Filter(f), "gain") => f.set_gain(y),
                        (Fx::Filter(f), "q") => f.set_q(y),
                        (Fx::Delay(d), "time") => d.set_time(y),
                        (Fx::Delay(d), "feedback") => d.feedback = y.clamp(0.0, 0.95),
                        (Fx::Delay(d), "wet") => d.wet = y,
                        (Fx::Delay(d), "dry") => d.dry = y,
                        (Fx::Dist(d), "drive") => d.set_drive(y),
                        (Fx::Dist(d), "mix") => d.mix = y,
                        (Fx::Crush(c), "bits") => c.set_bits(y),
                        (Fx::Crush(c), "rate") => c.set_rate(y),
                        (Fx::Crush(c), "mix") => c.mix = y,
                        (Fx::Mod(m), "rate") => m.rate_hz = y,
                        (Fx::Mod(m), "depth") => m.depth_ms = y,
                        (Fx::Mod(m), "feedback") => m.feedback = y.clamp(-0.95, 0.95),
                        (Fx::Mod(m), "mix") => m.mix = y,
                        _ => unreachable!("checked when the file was read"),
                    },
                }
            }
        }
    }

    /// A bus index from a cue, or Master when the cue came from another project.
    fn bus(&self, b: usize) -> usize {
        if b < self.bufs.len() { b } else { self.master }
    }

    /// Recomputes a positioned voice's pan and fade.
    fn place(&mut self, i: usize) {
        let v = &mut self.voices[i];
        if let Some(at) = v.at {
            let def = &self.project.def.sounds[v.sound];
            v.lr = crate::fx::positional(at, self.listener.0, self.listener.1, def.near, def.far);
        }
    }

    fn mix_voices(&mut self, n: usize, frame: u64, ev: &mut Producer<Event>) {
        let mut i = 0;
        while i < self.voices.len() {
            let Voice { id, sound: s, clip: c, gain: drawn, ratio, frame: pos, lr, fade, .. } = self.voices[i];
            let (clips, gain) = &self.project.sounds[s];
            let clip = &clips[c];
            let def = &self.project.def.sounds[s];
            let key = &mut self.key[..n * 2];
            let mut ended = match clip {
                Clip::Memory(d) if ratio != 1.0 => read_pitched(d, pos, ratio, def.looped, key),
                _ if def.looped => {
                    // Round and round on the file's own length, as ambience beds do.
                    let len = clip.frames();
                    let mut done = 0;
                    while done < n {
                        let at = (pos + done as u64) % len;
                        let k = (n - done).min((len - at) as usize);
                        clip.read(at, &mut key[done * 2..(done + k) * 2]);
                        done += k;
                    }
                    false
                }
                _ => {
                    clip.read(pos, key);
                    pos + n as u64 >= clip.frames()
                }
            };
            let g = gain * drawn;
            let (left, len) = fade;
            for (k, (o, v)) in self.bufs[def.bus][..n * 2].as_chunks_mut::<2>().0.iter_mut().zip(key.as_chunks::<2>().0).enumerate() {
                let f = if len == 0 { 1.0 } else { left.saturating_sub(k as u32) as f32 / len as f32 };
                o[0] += v[0] * g * lr[0] * f;
                o[1] += v[1] * g * lr[1] * f;
            }
            if len > 0 {
                ended |= left <= n as u32;
                self.voices[i].fade.0 = left.saturating_sub(n as u32);
            }
            if ended {
                self.voices.swap_remove(i);
                // shortcut: drops the event when the game has not polled for 4096 of them.
                let _ = ev.push(Event { player: 0, frame, song: 0, kind: EventKind::SoundEnded(id) });
            } else {
                self.voices[i].frame += n as u64;
                i += 1;
            }
        }
    }

    /// Runs every bus's effects in order, sends it on, and adds Master to `out`.
    fn finish(&mut self, out: &mut [f32]) {
        let n = out.len();
        for oi in 0..self.order.len() {
            let b = self.order[oi];
            for fi in 0..self.buses[b].fx.len() {
                if let Fx::Comp(_, side) = &self.buses[b].fx[fi] {
                    let k = side.unwrap_or(b);
                    self.key[..n].copy_from_slice(&self.bufs[k][..n]);
                }
                let buf = &mut self.bufs[b][..n];
                match &mut self.buses[b].fx[fi] {
                    Fx::Comp(c, _) => c.process(buf, &self.key[..n]),
                    Fx::Filter(l) => l.process(buf),
                    Fx::Delay(d) => d.process(buf),
                    Fx::Dist(d) => d.process(buf),
                    Fx::Crush(c) => c.process(buf),
                    Fx::Mod(m) => m.process(buf),
                    Fx::Rev(r) => r.process(buf),
                    Fx::Lim(l) => l.process(buf),
                    Fx::Tap(t) => t.push(buf),
                }
            }
            let g = self.buses[b].volume * self.buses[b].param_gain;
            match self.buses[b].send {
                Some(s) => {
                    let (src, dst) = if b < s {
                        let (a, z) = self.bufs.split_at_mut(s);
                        (&a[b], &mut z[0])
                    } else {
                        let (a, z) = self.bufs.split_at_mut(b);
                        (&z[0], &mut a[s])
                    };
                    for (d, v) in dst[..n].iter_mut().zip(&src[..n]) {
                        *d += v * g;
                    }
                }
                None => {
                    for (o, v) in out.iter_mut().zip(&self.bufs[b][..n]) {
                        *o += v * g;
                    }
                }
            }
        }
    }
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
    /// A sound from `play_sound` or `play_sound_at` ended or was stopped (`player` is 0).
    SoundEnded(u32),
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
    Mixer(Box<Mixer>),
    Sound { sound: usize, id: u32, at: Option<[f32; 3]> },
    MoveSound(u32, [f32; 3]),
    /// Sound id and fade-out frames.
    StopSound(u32, u32),
    Listener([f32; 3], [f32; 3]),
    ProjectParam(usize, f32),
    BusVolume(usize, f32),
    Reload(Box<Reload>),
}

/// A player swap for hot reload (REQ-DATA-003): a fresh player for the new cue, and where each of the old cue's
/// sections, parts and params sits in the new one (matched by name on the game thread).
struct Reload {
    player: Box<Player>,
    maps: Maps,
}

/// Where each of the old cue's sections, parts, params, stingers and scatters sits in the new one.
struct Maps {
    sections: Vec<Option<usize>>,
    parts: Vec<Option<usize>>,
    params: Vec<Option<usize>>,
    stingers: Vec<Option<usize>>,
    scatters: Vec<Option<usize>>,
}

impl Maps {
    fn get(v: &[Option<usize>], i: usize) -> Option<usize> {
        v.get(i).copied().flatten()
    }
}

/// What the audio thread hands back to be freed on the game thread.
enum Trash {
    Player(#[allow(dead_code)] Box<Player>),
    Mixer(#[allow(dead_code)] Box<Mixer>),
    Reload(#[allow(dead_code)] Box<Reload>),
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
    let empty = Arc::new(LoadedProject {
        def: data::parse("cuewerk 1", Path::new("")).expect("an empty project parses"),
        cues: vec![],
        sounds: vec![],
        rate,
    });
    let (mixer, _) = Mixer::build(&empty);
    let stamp = Arc::new(Stamp::new());
    let engine = Engine {
        frame: 0,
        commands: cmd_rx,
        events: ev_tx,
        trash: trash_tx,
        players: Vec::with_capacity(32),
        mixer,
        stamp: Arc::clone(&stamp),
        lead: crate::clock::Lead::new(rate),
        stereo: vec![0.0; MAX_BLOCK * 2].into_boxed_slice(),
    };
    let ctl = Controller {
        commands: cmd_tx,
        events: ev_rx,
        trash: trash_rx,
        next_id: 1,
        cues: HashMap::new(),
        clock: Clock::new(rate, stamp),
        project: empty,
        taps: vec![],
        next_sound: 1,
    };
    (engine, ctl)
}

pub struct Engine {
    frame: u64,
    commands: Consumer<Command>,
    events: Producer<Event>,
    trash: Producer<Trash>,
    mixer: Box<Mixer>,
    #[allow(clippy::vec_box)] // players arrive boxed through the command queue and are not moved again
    players: Vec<Box<Player>>,
    stamp: Arc<Stamp>,
    lead: crate::clock::Lead,
    /// Stereo scratch for `render_channels`.
    stereo: Box<[f32]>,
}

impl Engine {
    /// Frames rendered so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Fills `out` (interleaved, `channels` per frame) with the next frames. cuewerk renders stereo: one channel
    /// gets the average, channels past the first two get silence. Real-time safe.
    pub fn render_channels(&mut self, out: &mut [f32], channels: usize) {
        match channels {
            0 => return,
            2 => return self.render(out),
            _ => {}
        }
        let mut stereo = std::mem::take(&mut self.stereo);
        for chunk in out.chunks_mut(MAX_BLOCK * channels) {
            let st = &mut stereo[..chunk.len() / channels * 2];
            self.render(st);
            for (o, s) in chunk.chunks_exact_mut(channels).zip(st.as_chunks::<2>().0) {
                if channels == 1 {
                    o[0] = (s[0] + s[1]) * 0.5;
                } else {
                    o[0] = s[0];
                    o[1] = s[1];
                    o[2..].fill(0.0);
                }
            }
        }
        self.stereo = stereo;
    }

    /// Fills `out` (interleaved stereo) with the next frames. Real-time safe: no allocation, no locks.
    pub fn render(&mut self, out: &mut [f32]) {
        let start = self.frame;
        let lead = self.lead.update(start, self.stamp.nanos(Instant::now()));
        self.stamp.store(start + out.len() as u64 / 2, lead);
        while let Ok(cmd) = self.commands.pop() {
            self.apply(cmd);
        }
        for chunk in out.chunks_mut(MAX_BLOCK * 2) {
            chunk.fill(0.0);
            let n = chunk.len() / 2;
            for b in &mut self.mixer.bufs {
                b[..n * 2].fill(0.0);
            }
            let mut i = 0;
            while i < self.players.len() {
                let p = &mut self.players[i];
                p.render(&mut self.mixer, n, self.frame, &mut self.events);
                if p.ended {
                    let dead = self.players.swap_remove(i);
                    // shortcut: drops on the audio thread if the game stops polling for 64 ended players.
                    self.discard(Trash::Player(dead));
                } else {
                    i += 1;
                }
            }
            self.mixer.mix_voices(n, self.frame, &mut self.events);
            self.mixer.finish(chunk);
            self.frame += n as u64;
        }
    }

    /// Hands `t` to the game thread to free. Freeing here would break the audio thread's rules, so when the game
    /// has not polled for 64 of them it is leaked instead.
    fn discard(&mut self, t: Trash) {
        if let Err(rtrb::PushError::Full(t)) = self.trash.push(t) {
            // shortcut: leaks while the game does not poll; a game that never polls also loses its events.
            std::mem::forget(t);
        }
    }

    fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Mixer(mut m) => {
                // Playing sounds go on in the new mixer when it has a sound of the same name (looping speakers
                // survive a reload); `carry` maps old sound indexes to new ones.
                std::mem::swap(&mut m.voices, &mut self.mixer.voices);
                let carry = std::mem::take(&mut m.carry);
                let (ev, frame) = (&mut self.events, self.frame);
                m.voices.retain_mut(|v| match carry.get(v.sound).copied().flatten() {
                    Some(s) => {
                        v.sound = s;
                        v.clip = v.clip.min(m.project.sounds[s].0.len() - 1);
                        true
                    }
                    None => {
                        let _ = ev.push(Event { player: 0, frame, song: 0, kind: EventKind::SoundEnded(v.id) });
                        false
                    }
                });
                m.carry = carry;
                m.listener = self.mixer.listener;
                // The new project's near and far may differ.
                for i in 0..m.voices.len() {
                    m.place(i);
                }
                let old = std::mem::replace(&mut self.mixer, m);
                self.discard(Trash::Mixer(old));
                return;
            }
            Command::Sound { sound, id, at } => {
                let m = &mut self.mixer;
                if sound >= m.project.sounds.len() || m.voices.len() >= VOICE_CAP {
                    // Dropped: still tell the game, so whatever waits for its end goes on.
                    let _ = self.events.push(Event { player: 0, frame: self.frame, song: 0, kind: EventKind::SoundEnded(id) });
                } else {
                    let def = &m.project.def.sounds[sound];
                    let p = &mut m.picks[sound];
                    let clip = p.next(def.order);
                    let gain = db_to_lin(p.rng.range((def.vary_gain_db.0 as f64, def.vary_gain_db.1 as f64)) as f32);
                    let ratio = 2f64.powf(p.rng.range((def.pitch.0 as f64, def.pitch.1 as f64)) / 12.0);
                    m.voices.push(Voice { id, fade: (0, 0), sound, clip, gain, ratio, frame: 0, lr: [1.0, 1.0], at });
                    m.place(m.voices.len() - 1);
                }
                return;
            }
            Command::StopSound(id, frames) => {
                if let Some(v) = self.mixer.voices.iter_mut().find(|v| v.id == id && v.fade.1 == 0) {
                    v.fade = (frames, frames);
                }
                return;
            }
            Command::MoveSound(id, at) => {
                if let Some(i) = self.mixer.voices.iter().position(|v| v.id == id) {
                    self.mixer.voices[i].at = Some(at);
                    self.mixer.place(i);
                }
                return;
            }
            Command::Listener(pos, right) => {
                self.mixer.listener = (pos, right);
                for i in 0..self.mixer.voices.len() {
                    self.mixer.place(i);
                }
                return;
            }
            Command::ProjectParam(i, v) => {
                if let Some(x) = self.mixer.param_values.get_mut(i) {
                    *x = v;
                    self.mixer.update_params();
                }
                return;
            }
            Command::BusVolume(b, db) => {
                if let Some(bus) = self.mixer.buses.get_mut(b) {
                    bus.volume = db_to_lin(db);
                }
                return;
            }
            Command::Reload(mut r) => {
                if let Some(old) = self.players.iter_mut().find(|p| p.id == r.player.id) {
                    r.player.take_over(old, &r.maps);
                    std::mem::swap(old, &mut r.player);
                }
                // The old player (now in `r`) and the maps are freed on the game thread.
                self.discard(Trash::Reload(r));
                return;
            }
            _ => {}
        }
        let id = match &cmd {
            Command::Play(_) | Command::Mixer(_) | Command::Sound { .. } | Command::StopSound(..) | Command::MoveSound(..) | Command::Listener(..) | Command::ProjectParam(..) | Command::BusVolume(..) | Command::Reload(_) => 0,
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
            Command::Play(_) | Command::Mixer(_) | Command::Sound { .. } | Command::StopSound(..) | Command::MoveSound(..) | Command::Listener(..) | Command::ProjectParam(..) | Command::BusVolume(..) | Command::Reload(_) => {
                unreachable!()
            }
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
    trash: Consumer<Trash>,
    project: Arc<LoadedProject>,
    taps: Vec<(usize, Arc<SpectrumTap>)>,
    next_id: PlayerId,
    cues: HashMap<PlayerId, Arc<LoadedCue>>,
    /// Listener position and right-hand direction for `play_sound_at`.
    /// Id for the next `play_sound_at`.
    next_sound: u32,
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
        let seed = cue.def.seed.unwrap_or_else(random_seed);
        let mut p = Box::new(Player::new(id, Arc::clone(cue)));
        p.seed(seed);
        self.send(Command::Play(p))?;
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

    /// Moves to `section` at the first allowed boundary at or after `earliest_bar`.
    /// The chosen bar arrives as `EventKind::Scheduled`.
    pub fn go_after(&mut self, id: PlayerId, section: &str, earliest_bar: i64, at: Option<Timing>) -> Result<(), Error> {
        let s = self.lookup(id, "section", section, Cue::section)?;
        self.send(Command::Go { id, section: s, at, fade_beats: 0.0, after_bar: Some(earliest_bar) })
    }

    /// Fades a part on or off over `fade_beats`, starting at `at`. `@role` fades every part with that role (none is
    /// fine: the cue may not have one).
    pub fn set_part(&mut self, id: PlayerId, part: &str, on: bool, fade_beats: f64, at: Timing) -> Result<(), Error> {
        let c = self.cue(id)?;
        let parts = c.def.parts_named(part).ok_or_else(|| Error::Unknown { kind: "part", name: part.into(), cue: c.def.name.clone() })?;
        for p in parts {
            self.send(Command::Part { id, part: p, on, fade_beats, at })?;
        }
        Ok(())
    }

    /// Sends `EventKind::Due(token)` at the head of `bar` (at once when it has passed).
    pub fn at_bar(&mut self, id: PlayerId, bar: i64, token: u64) -> Result<(), Error> {
        self.cue(id)?;
        self.send(Command::AtBar(id, bar, token))
    }

    /// Drops the cue's music by `db` at `at`, holds for `hold_beats`, then recovers over `release_beats`.
    /// Stingers are not ducked.
    pub fn duck(&mut self, id: PlayerId, db: f32, hold_beats: f64, release_beats: f64, at: Timing) -> Result<(), Error> {
        self.cue(id)?;
        self.send(Command::Duck { id, db, hold_beats, release_beats, at })
    }

    pub fn stinger(&mut self, id: PlayerId, stinger: &str, at: Timing) -> Result<(), Error> {
        let s = self.lookup(id, "stinger", stinger, Cue::stinger)?;
        self.send(Command::Stinger(id, s, at))
    }

    /// Jumps to `secs` of song time along the default path (first section, then each `next`), e.g. to skip the intro.
    pub fn seek(&mut self, id: PlayerId, secs: f64) -> Result<(), Error> {
        let c = self.cue(id)?;
        let frame = (secs.max(0.0) * c.rate as f64).round() as u64;
        self.send(Command::Seek(id, frame))
    }

    /// Switches the buses, project parameters and sounds to `project`'s (REQ-CORE-003).
    pub fn set_project(&mut self, project: &Arc<LoadedProject>) -> Result<(), Error> {
        let (mut m, taps) = Mixer::build(project);
        m.carry = self.project.def.sounds.iter().map(|s| project.def.sound(&s.name)).collect();
        self.send(Command::Mixer(m))?;
        self.project = Arc::clone(project);
        self.taps = taps;
        Ok(())
    }

    fn project_lookup(&self, kind: &'static str, name: &str, f: impl Fn(&Project, &str) -> Option<usize>) -> Result<usize, Error> {
        f(&self.project.def, name).ok_or_else(|| Error::Unknown { kind, name: name.into(), cue: "(project)".into() })
    }

    /// Hot reload (REQ-DATA-003): switches to `project` like `set_project`, and every playing cue that the new
    /// project still has switches to its new content where it is: same section (by name) and place in it, parts
    /// on or off and params as they were. A cue the new project lacks plays on unchanged.
    pub fn reload(&mut self, project: &Arc<LoadedProject>) -> Result<(), Error> {
        self.set_project(project)?;
        let ids: Vec<PlayerId> = self.cues.keys().copied().collect();
        for id in ids {
            let old = Arc::clone(&self.cues[&id]);
            let Some(new) = project.cue(&old.def.name).cloned() else { continue };
            let scatter = |c: &Cue, name: &str| c.scatters.iter().position(|s| c.parts[s.part] == name);
            let maps = Maps {
                sections: old.def.sections.iter().map(|s| new.def.section(&s.name)).collect(),
                parts: old.def.parts.iter().map(|p| new.def.part(p)).collect(),
                params: old.def.params.iter().map(|p| new.def.param(&p.name)).collect(),
                stingers: old.def.stingers.iter().map(|s| new.def.stinger(&s.name)).collect(),
                scatters: old.def.scatters.iter().map(|s| scatter(&new.def, &old.def.parts[s.part])).collect(),
            };
            let r = Reload { player: Box::new(Player::new(id, Arc::clone(&new))), maps };
            self.send(Command::Reload(Box::new(r)))?;
            self.cues.insert(id, new);
        }
        Ok(())
    }

    /// Plays a sound effect from the project on its bus, now.
    /// Returns an id for `stop_sound`; `EventKind::SoundEnded` brings it back when the sound ends.
    pub fn play_sound(&mut self, sound: &str) -> Result<u32, Error> {
        let s = self.project_lookup("sound", sound, Project::sound)?;
        let id = self.sound_id();
        self.send(Command::Sound { sound: s, id, at: None })?;
        Ok(id)
    }

    fn sound_id(&mut self) -> u32 {
        let id = self.next_sound;
        self.next_sound = self.next_sound.wrapping_add(1).max(1);
        id
    }

    /// Stops a sound from `play_sound` or `play_sound_at`, fading out over `fade_secs` (looping sounds play until
    /// stopped). Nothing happens once it has ended.
    pub fn stop_sound(&mut self, id: u32, fade_secs: f64) -> Result<(), Error> {
        let frames = (fade_secs.max(0.0) * self.clock.rate() as f64).round() as u32;
        self.send(Command::StopSound(id, frames.max(1)))
    }

    /// Plays a sound effect at `position`, panned and faded for the listener (REQ-AMB-005). Returns an id for
    /// `move_sound`.
    pub fn play_sound_at(&mut self, sound: &str, position: [f32; 3]) -> Result<u32, Error> {
        let s = self.project_lookup("sound", sound, Project::sound)?;
        let id = self.sound_id();
        self.send(Command::Sound { sound: s, id, at: Some(position) })?;
        Ok(id)
    }

    /// Moves a sound from `play_sound_at`; its pan and fade follow from the next block. Nothing happens once
    /// it has ended.
    pub fn move_sound(&mut self, id: u32, position: [f32; 3]) -> Result<(), Error> {
        self.send(Command::MoveSound(id, position))
    }

    /// Sets where the listener is and which way is its right; playing positioned sounds follow.
    pub fn set_listener(&mut self, position: [f32; 3], right: [f32; 3]) -> Result<(), Error> {
        self.send(Command::Listener(position, right))
    }

    pub fn set_project_param(&mut self, param: &str, value: f32) -> Result<(), Error> {
        let p = self.project_lookup("param", param, Project::param)?;
        self.send(Command::ProjectParam(p, value.clamp(0.0, 1.0)))
    }

    pub fn set_bus_volume(&mut self, bus: &str, db: f32) -> Result<(), Error> {
        let b = self.project_lookup("bus", bus, Project::bus)?;
        self.send(Command::BusVolume(b, db))
    }

    /// Band levels of a bus with a `spectrum` effect: `count` bands from `low` to `high` Hz, log spaced.
    pub fn spectrum(&self, bus: &str, count: usize, low: f32, high: f32) -> Result<Vec<f32>, Error> {
        let b = self.project_lookup("bus", bus, Project::bus)?;
        match self.taps.iter().find(|(i, _)| *i == b) {
            Some((_, t)) => Ok(t.bands(count, low, high)),
            None => Err(Error::Unknown { kind: "spectrum on bus", name: bus.into(), cue: "(project)".into() }),
        }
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
    Scatter(usize),
}

/// A playing scatter one-shot: source frame = (song frame - start) * ratio.
struct ScatterVoice {
    scatter: usize,
    clip: usize,
    start: u64,
    ratio: f64,
    lr: [f32; 2],
}

/// A seed that differs per call (for draws the data did not seed).
fn random_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u8(0);
    h.finish()
}

/// Fills `out` from in-memory stereo `data` played at `ratio` times speed, from output frame `from`, with
/// linear interpolation and silence past the end. Returns true when the end was reached.
fn read_pitched(data: &[f32], from: u64, ratio: f64, looped: bool, out: &mut [f32]) -> bool {
    let frames = data.len() / 2;
    let mut ended = false;
    for (i, o) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let t = (from + i as u64) as f64 * ratio;
        if looped {
            let t = t % frames as f64;
            let k = (t as usize).min(frames - 1);
            let (k1, x) = ((k + 1) % frames, (t - k as f64) as f32);
            for c in 0..2 {
                o[c] = data[k * 2 + c] + (data[k1 * 2 + c] - data[k * 2 + c]) * x;
            }
            continue;
        }
        let k = t as usize;
        if k + 1 >= frames {
            *o = [0.0; 2];
            ended = true;
            continue;
        }
        let x = (t - k as f64) as f32;
        for c in 0..2 {
            o[c] = data[k * 2 + c] + (data[k * 2 + 2 + c] - data[k * 2 + c]) * x;
        }
    }
    ended
}

/// xorshift64*: small, fast and the same everywhere, so a seed replays exactly.
#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        // Spread small seeds and avoid the all-zero state.
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// Uniform in [0, 1).
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, (lo, hi): (f64, f64)) -> f64 {
        lo + (hi - lo) * self.next()
    }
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
    lowpass: Option<Filter>,
    sched: Vec<(u64, Action)>,
    go: Option<(usize, u64, u64)>,
    deferred_go: Option<(usize, Option<Timing>, i64)>,
    at_bars: Vec<(i64, u64)>,
    duck: Option<(u64, Duck)>,
    stingers: Vec<StingerVoice>,
    rng: Rng,
    /// Song frame of each scatter's next draw.
    scatter_next: Vec<u64>,
    scatter_voices: Vec<ScatterVoice>,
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
            lowpass: has_lowpass.then(|| Filter::lowpass(cue.rate, cue.rate as f32 / 2.0)),
            sched: Vec::with_capacity(SCHED_CAP),
            go: None,
            deferred_go: None,
            at_bars: Vec::with_capacity(SCHED_CAP),
            duck: None,
            stingers: Vec::with_capacity(STINGER_CAP),
            rng: Rng::new(0),
            scatter_next: vec![u64::MAX; cue.scatters.len()],
            scatter_voices: Vec::with_capacity(SCATTER_CAP),
            read: vec![0.0; MAX_BLOCK * 2],
            mix: vec![0.0; MAX_BLOCK * 2],
            cue,
        };
        if let Some(s) = p.cue.def.start_state
            && let Some(parts) = &p.cue.def.states[s].parts
        {
            for (i, &governed) in p.cue.governed.iter().enumerate() {
                if governed {
                    let v = if parts.contains(&i) { 1.0 } else { 0.0 };
                    p.part[i] = Ramp { from: v, to: v, start: 0, len: 0 };
                }
            }
        }
        p.update_params();
        p
    }

    /// Seeds the scatters' random draws and draws each one's first time.
    fn seed(&mut self, seed: u64) {
        self.rng = Rng::new(seed);
        for i in 0..self.scatter_next.len() {
            self.scatter_next[i] = self.pos + self.rng.range(self.cue.scatters[i].interval).round().max(1.0) as u64;
        }
    }

    /// Starts a one-shot of scatter `i` at song frame `p`, drawing its file, gain, pitch and pan.
    fn spawn(&mut self, i: usize, p: u64) {
        let s = &self.cue.def.scatters[i];
        let n = self.cue.scatters[i].clips.len();
        let clip = ((self.rng.next() * n as f64) as usize).min(n - 1);
        let gain = db_to_lin(self.rng.range((s.gain_db.0 as f64, s.gain_db.1 as f64)) as f32);
        let ratio = 2f64.powf(self.rng.range((s.pitch.0 as f64, s.pitch.1 as f64)) / 12.0);
        let [l, r] = crate::fx::pan(self.rng.range((s.pan.0 as f64, s.pan.1 as f64)) as f32);
        if self.scatter_voices.len() < SCATTER_CAP {
            self.scatter_voices.push(ScatterVoice { scatter: i, clip, start: p, ratio, lr: [l * gain, r * gain] });
        }
    }

    /// Takes over `old`'s place for hot reload: song position, section (mapped by name; its place in it kept,
    /// or ending now if the new one is shorter), an outgoing crossfade, part gains, param values, what was
    /// scheduled (switches, part fades, ducking, stingers, bar tokens) and playing stingers and scatters, each
    /// kept when the new cue still has what it names. Real-time safe: every list was preallocated to its cap.
    fn take_over(&mut self, old: &Player, m: &Maps) {
        self.pos = old.pos;
        self.started = old.started;
        self.ended = old.ended;
        let inst = |i: Inst, s: usize, cue: &LoadedCue| {
            let offset = old.pos.saturating_sub(i.start);
            Inst { section: s, start: old.pos - offset.min(cue.sections[s].len), fade: i.fade }
        };
        match Maps::get(&m.sections, old.cur.section) {
            Some(s) => {
                self.cur = inst(old.cur, s, &self.cue);
                self.base = old.base;
                self.next_beat = old.next_beat;
            }
            None => {
                // The section is gone: start the new cue's first section here, counting beats on.
                self.cur = Inst { section: 0, start: old.pos, fade: None };
                self.base = old.base + old.next_beat as i64;
                self.next_beat = 0;
            }
        }
        self.out = old.out.and_then(|o| Maps::get(&m.sections, o.section).map(|s| inst(o, s, &self.cue)));
        self.go = old.go.and_then(|(s, t, f)| Some((Maps::get(&m.sections, s)?, t, f)));
        self.deferred_go = old.deferred_go.and_then(|(s, at, b)| Some((Maps::get(&m.sections, s)?, at, b)));
        for (i, r) in old.part.iter().enumerate() {
            if let Some(j) = Maps::get(&m.parts, i) {
                self.part[j] = *r;
            }
        }
        for (i, v) in old.param_values.iter().enumerate() {
            if let Some(j) = Maps::get(&m.params, i) {
                self.param_values[j] = *v;
            }
        }
        for &(t, a) in &old.sched {
            let a = match a {
                Action::Part { part, on, len } => Maps::get(&m.parts, part).map(|part| Action::Part { part, on, len }),
                Action::Duck(d) => Some(Action::Duck(d)),
                Action::Stinger(i) => Maps::get(&m.stingers, i).map(Action::Stinger),
                Action::Scatter(i) => Maps::get(&m.scatters, i).map(Action::Scatter),
            };
            if let Some(a) = a {
                self.schedule(t, a);
            }
        }
        self.at_bars.extend(old.at_bars.iter().copied().take(SCHED_CAP));
        self.duck = old.duck;
        for v in &old.stingers {
            if let Some(idx) = Maps::get(&m.stingers, v.idx) {
                self.stingers.push(StingerVoice { idx, start: v.start });
            }
        }
        self.rng = old.rng;
        for i in 0..self.scatter_next.len() {
            self.scatter_next[i] = old.pos + self.rng.range(self.cue.scatters[i].interval).round().max(1.0) as u64;
        }
        for (i, &t) in old.scatter_next.iter().enumerate() {
            if let Some(j) = Maps::get(&m.scatters, i) {
                self.scatter_next[j] = t;
            }
        }
        for v in &old.scatter_voices {
            if let Some(scatter) = Maps::get(&m.scatters, v.scatter)
                && v.clip < self.cue.scatters[scatter].clips.len()
            {
                self.scatter_voices.push(ScatterVoice { scatter, ..*v });
            }
        }
        self.update_params();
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
            lp.glide_to(c);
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
        // One-shots count from their start; after a jump they would play from the wrong place (or before it).
        self.stingers.clear();
        self.scatter_voices.clear();
        for i in 0..self.scatter_next.len() {
            self.scatter_next[i] = song + self.rng.range(self.cue.scatters[i].interval).round().max(1.0) as u64;
        }
    }

    fn render(&mut self, mixer: &mut Mixer, n: usize, frame0: u64, ev: &mut Producer<Event>) {
        let n = n as u64;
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
            for &t in &self.scatter_next {
                e = e.min(t);
            }
            debug_assert!(e > p, "everything due at {p} was applied");
            let lo = ((p - p0) * 2) as usize;
            let hi = ((e - p0) * 2) as usize;
            self.mix_range(p, e, mixer, lo, hi);
            p = e;
            self.pos = p;
        }
        self.pos = end;
    }

    /// Applies everything that happens at song frame `p` (engine frame `f`), in order:
    /// section end or switch, scheduled actions, then the beat.
    fn process_due(&mut self, p: u64, f: u64, ev: &mut Producer<Event>) {
        let ambience = self.cue.def.ambience;
        if !self.started {
            self.started = true;
            if !ambience {
                self.emit(ev, f, p, EventKind::Section(self.cur.section));
            }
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
            if !ambience {
                self.emit(ev, f, p, EventKind::Section(s));
            }
        }
        for i in 0..self.scatter_next.len() {
            if self.scatter_next[i] <= p {
                match self.cue.def.scatters[i].at {
                    Some(at) => {
                        let t = self.target(at).0;
                        self.schedule(t, Action::Scatter(i));
                    }
                    None => self.spawn(i, p),
                }
                self.scatter_next[i] = p + self.rng.range(self.cue.scatters[i].interval).round().max(1.0) as u64;
            }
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
                    Action::Scatter(s) => self.spawn(s, p),
                }
            } else {
                i += 1;
            }
        }
        if self.next_beat < self.cue.sections[self.cur.section].beats && self.beat_frame(self.next_beat) == p {
            let k = self.next_beat;
            self.next_beat += 1;
            let beat = self.base + k as i64;
            if !ambience {
                self.emit(ev, f, p, EventKind::Beat(beat));
            }
            let meter = self.cue.def.meter as u64;
            if k.is_multiple_of(meter) {
                let bar = beat.div_euclid(meter as i64);
                if !ambience {
                    self.emit(ev, f, p, EventKind::Bar(bar));
                }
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

    fn mix_range(&mut self, p: u64, e: u64, mixer: &mut Mixer, lo: usize, hi: usize) {
        let mb = mixer.bus(self.cue.def.bus);
        let out = &mut mixer.bufs[mb][lo..hi];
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
        for (part, clip, gain) in &self.cue.beds {
            // Each bed loops on its own length, from song frame 0.
            let read = &mut self.read[..n * 2];
            let len = clip.frames();
            let mut done = 0;
            while done < n {
                let at = (p + done as u64) % len;
                let k = (n - done).min((len - at) as usize);
                clip.read(at, &mut read[done * 2..(done + k) * 2]);
                done += k;
            }
            let (ramp, g) = (self.part[*part], gain * self.param_gain[*part]);
            for (i, fr) in read.as_chunks::<2>().0.iter().enumerate() {
                let gg = g * ramp.at(p + i as u64);
                mix[i * 2] += fr[0] * gg;
                mix[i * 2 + 1] += fr[1] * gg;
            }
        }
        let mut v = 0;
        while v < self.scatter_voices.len() {
            let sv = &self.scatter_voices[v];
            let part = self.cue.def.scatters[sv.scatter].part;
            let data = &self.cue.scatters[sv.scatter].clips[sv.clip];
            let frames = data.len() / 2;
            let (ramp, g) = (self.part[part], self.param_gain[part]);
            let mut ended = false;
            for i in 0..n {
                let f = p + i as u64;
                let t = (f - sv.start) as f64 * sv.ratio;
                let k = t as usize;
                if k + 1 >= frames {
                    ended = true;
                    break;
                }
                let x = (t - k as f64) as f32;
                let gg = g * ramp.at(f);
                for c in 0..2 {
                    let s = data[k * 2 + c] + (data[k * 2 + 2 + c] - data[k * 2 + c]) * x;
                    mix[i * 2 + c] += s * sv.lr[c] * gg;
                }
            }
            if ended {
                self.scatter_voices.swap_remove(v);
            } else {
                v += 1;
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
        let cue_bus = self.cue.def.bus;
        let mut i = 0;
        while i < self.stingers.len() {
            let v = &self.stingers[i];
            let (clip, gain, bus) = &self.cue.stingers[v.idx];
            let read = &mut self.read[..n * 2];
            clip.read(p - v.start, read);
            let b = mixer.bus(bus.unwrap_or(cue_bus));
            for (o, s) in mixer.bufs[b][lo..hi].iter_mut().zip(read.iter()) {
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
