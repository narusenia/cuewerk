//! Cue descriptions read from KDL (REQ-DATA-001, ADR-0007).
//!
//! ```kdl
//! cuewerk 1
//! cue "battle" bpm=184 meter=4 title="Test 184" {
//!     section "intro" next="loop" { part "all" "intro.wav" }
//!     section "loop" next="loop" exit="every 4" {
//!         part "drums" "loop_drums.wav" gain=-8
//!         part "bass" "loop_bass.wav"
//!         marker "drop" bar=8
//!     }
//!     section "outro" { part "all" "outro.wav" }
//!     state "player" parts="drums,bass" at="bar" fade=1
//!     state "won" section="outro"
//!     param "danger" default=0 {
//!         volume "drums" 0 -80 1 0
//!         lowpass 0 20000 1 800
//!     }
//!     stinger "win" "win.wav" gain=-3
//! }
//! ```
//!
//! A file is a project: besides cues it may hold buses, project parameters and sound effects (REQ-CORE-003).
//!
//! ```kdl
//! bus "Music" volume=-4 {
//!     compressor sidechain="SFX" threshold=-18 ratio=2 attack=2 release=60   // ms
//!     lowpass cutoff=20000
//!     spectrum
//! }
//! bus "Room" send="SFX" { reverb room=0.5 damping=0.5 wet=0.2 dry=1 }
//! bus "SFX"
//! bus "Master" { limiter ceiling=-0.3 }      // always there; defined here only to add effects
//! param "far" default=0 { lowpass "Music" 0 12000 1 220; volume "Music" 0 0 1 -6 }
//! sound "click" "click.wav" bus="SFX" gain=-3
//! sound "step" "step.wav" near=1 far=30   // played at a position: full volume up to near, silent at far
//! cue "battle" bpm=184 bus="Music" { ... stinger "win" "win.wav" bus="SFX" }
//! ```
//!
//! Buses send to `Master` unless `send=` names another. Unknown properties on `cue` are kept as metadata
//! for the game; anything else unknown is an error.

use std::fmt;
use std::path::{Path, PathBuf};

use kdl::{KdlDocument, KdlNode, KdlValue};

pub use crate::fx::FilterKind;

pub const VERSION: i128 = 1;

/// A load error that names the file, the line and what is wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadError {
    pub file: PathBuf,
    pub line: usize, // 0 when the error is not tied to a line (e.g. a missing file)
    pub message: String,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "{}:{}: {}", self.file.display(), self.line, self.message)
        } else {
            write!(f, "{}: {}", self.file.display(), self.message)
        }
    }
}

impl std::error::Error for LoadError {}

/// When a change takes effect, measured within the playing section (REQ-MUSIC-001).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Timing {
    Now,
    Beat,
    Bar,
    /// Every N bars counted from the section start.
    Every(u32),
    End,
}

impl Timing {
    /// Parses `now`, `beat`, `bar`, `end`, `every 4` or `every:4`.
    pub fn parse(s: &str) -> Option<Timing> {
        Some(match s {
            "now" => Timing::Now,
            "beat" => Timing::Beat,
            "bar" => Timing::Bar,
            "end" => Timing::End,
            _ => {
                let n = s.strip_prefix("every")?.trim_start_matches([' ', ':']).parse().ok()?;
                if n == 0 {
                    return None;
                }
                Timing::Every(n)
            }
        })
    }
}

/// Everything one file defines.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    /// Always holds `Master`.
    pub buses: Vec<Bus>,
    pub params: Vec<ProjectParam>,
    pub sounds: Vec<Sound>,
    pub cues: Vec<Cue>,
}

impl Project {
    /// Every sound file the project names, sorted, each once.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self.sounds.iter().flat_map(|s| s.files.iter().cloned()).collect();
        for c in &self.cues {
            files.extend(c.sections.iter().flat_map(|s| s.files.iter().map(|f| f.file.clone())));
            files.extend(c.stingers.iter().map(|s| s.file.clone()));
            files.extend(c.beds.iter().map(|b| b.file.clone()));
            files.extend(c.scatters.iter().flat_map(|s| s.files.iter().cloned()));
        }
        files.sort();
        files.dedup();
        files
    }

    pub fn bus(&self, name: &str) -> Option<usize> {
        self.buses.iter().position(|b| b.name == name)
    }
    pub fn master(&self) -> usize {
        self.bus(MASTER).expect("projects always hold Master")
    }
    pub fn param(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|p| p.name == name)
    }
    pub fn sound(&self, name: &str) -> Option<usize> {
        self.sounds.iter().position(|s| s.name == name)
    }
    pub fn cue(&self, name: &str) -> Option<&Cue> {
        self.cues.iter().find(|c| c.name == name)
    }
}

pub const MASTER: &str = "Master";

#[derive(Debug, Clone, PartialEq)]
pub struct Bus {
    pub name: String,
    /// Bus this one feeds; `None` only for `Master`.
    pub send: Option<usize>,
    pub volume_db: f32,
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Ducks the bus by the level of `sidechain` (or its own level). Times in ms.
    Compressor { sidechain: Option<usize>, threshold_db: f32, ratio: f32, attack_ms: f32, release_ms: f32 },
    /// lowpass, highpass, lowshelf, highshelf or peak (EQ bands are several of these in a row).
    Filter { kind: FilterKind, freq_hz: f32, gain_db: f32, q: f32 },
    Reverb { room: f32, damping: f32, wet: f32, dry: f32 },
    Limiter { ceiling_db: f32 },
    /// Keeps recent samples so the game can read band levels.
    Spectrum,
    Delay { time_ms: f32, feedback: f32, wet: f32, dry: f32 },
    Distortion { drive_db: f32, mix: f32 },
    Bitcrush { bits: f32, rate_hz: f32, mix: f32 },
    Chorus { rate_hz: f32, depth_ms: f32, mix: f32 },
    Flanger { rate_hz: f32, depth_ms: f32, feedback: f32, mix: f32 },
}

impl Effect {
    /// The KDL node name.
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Compressor { .. } => "compressor",
            Effect::Filter { kind: FilterKind::Lowpass, .. } => "lowpass",
            Effect::Filter { kind: FilterKind::Highpass, .. } => "highpass",
            Effect::Filter { kind: FilterKind::LowShelf, .. } => "lowshelf",
            Effect::Filter { kind: FilterKind::HighShelf, .. } => "highshelf",
            Effect::Filter { kind: FilterKind::Peak, .. } => "peak",
            Effect::Reverb { .. } => "reverb",
            Effect::Limiter { .. } => "limiter",
            Effect::Spectrum => "spectrum",
            Effect::Delay { .. } => "delay",
            Effect::Distortion { .. } => "distortion",
            Effect::Bitcrush { .. } => "bitcrush",
            Effect::Chorus { .. } => "chorus",
            Effect::Flanger { .. } => "flanger",
        }
    }

    /// The values a project param can move.
    pub fn moving(&self) -> &'static [&'static str] {
        match self.name() {
            "lowpass" | "highpass" => &["cutoff", "q"],
            "lowshelf" | "highshelf" => &["freq", "gain"],
            "peak" => &["freq", "gain", "q"],
            "delay" => &["time", "feedback", "wet", "dry"],
            "distortion" => &["drive", "mix"],
            "bitcrush" => &["bits", "rate", "mix"],
            "chorus" => &["rate", "depth", "mix"],
            "flanger" => &["rate", "depth", "feedback", "mix"],
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BusTarget {
    /// Bus volume in dB, on top of `volume=`.
    Volume(usize),
    /// A value (`Effect::moving`) of the bus's effect at this index: `lowpass` is its cutoff in Hz.
    Effect { bus: usize, fx: usize, value: &'static str },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectParam {
    pub name: String,
    pub default: f32,
    pub targets: Vec<(BusTarget, Vec<(f32, f32)>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub name: String,
    /// One is picked per play, by `order`.
    pub files: Vec<PathBuf>,
    pub order: Order,
    /// Drawn per play and added to `gain_db` (dB), and the pitch in semitones; (0, 0) for none.
    pub vary_gain_db: (f32, f32),
    pub pitch: (f32, f32),
    /// Seed for the draws; `None` draws a new one each time the project is set.
    pub seed: Option<u64>,
    pub bus: usize,
    pub gain_db: f32,
    /// Distance attenuation for positioned plays (REQ-AMB-005): full volume up to `near`, falling linearly to
    /// silence at `far`; none without `far`.
    pub near: f32,
    pub far: Option<f32>,
    /// Plays round and round until stopped (`stop_sound`).
    pub looped: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub name: String,
    /// Bus the music plays on.
    pub bus: usize,
    pub bpm: f64,
    pub meter: u32,
    /// Unknown `cue` properties, for the game (title, key, ...).
    pub meta: Vec<(String, String)>,
    pub sections: Vec<Section>,
    /// Part names across all sections; `PartFile::part` indexes this.
    pub parts: Vec<String>,
    /// (part, role) pairs from `role=` on parts (REQ-MUSIC-008); `@role` names every part with that role.
    pub part_roles: Vec<(usize, String)>,
    pub states: Vec<State>,
    pub params: Vec<Param>,
    pub stingers: Vec<Stinger>,
    /// Randomized one-shots (REQ-AMB-002); each is also a part, so states and params reach it.
    pub scatters: Vec<Scatter>,
    /// Seed for the scatters' random draws; `None` draws a new one each play.
    pub seed: Option<u64>,
    /// An `ambience` node (REQ-AMB-001, ADR-0011): no tempo or sections; it counts in seconds (60 BPM in 1/4),
    /// sends no section, beat or bar events, and its beds loop on their own lengths.
    pub ambience: bool,
    /// Ambience beds; each is also a part.
    pub beds: Vec<Bed>,
    /// State applied at once when the cue starts (ambience `state=`).
    pub start_state: Option<usize>,
}

/// How a sound with several files picks one per play.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    /// Any file but the last one played.
    Random,
    /// In the order written, round and round.
    Sequence,
    /// Every file once in a random order, then again in a new order (never the same file twice in a row).
    Shuffle,
}

/// A looping ambience layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Bed {
    pub part: usize,
    pub file: PathBuf,
    pub gain_db: f32,
}

/// Randomized one-shots: one of `files` every `interval` seconds, with gain (dB), pitch (semitones) and pan
/// (-1 left to 1 right) drawn from their ranges; with `at`, each start waits for the cue's next beat or bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Scatter {
    pub part: usize,
    pub files: Vec<PathBuf>,
    pub interval: (f64, f64),
    pub gain_db: (f32, f32),
    pub pitch: (f32, f32),
    pub pan: (f32, f32),
    pub at: Option<Timing>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub name: String,
    /// Section that follows when this one ends; `None` ends the cue.
    pub next: Option<usize>,
    /// Default timing for leaving this section.
    pub exit: Timing,
    pub files: Vec<PartFile>,
    pub markers: Vec<Marker>,
    /// `role=`: `@role` names this section (one section per role in a cue).
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartFile {
    pub part: usize,
    pub file: PathBuf,
    pub gain_db: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub name: String,
    /// Bar within the section, from 0.
    pub bar: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub name: String,
    /// Parts that sound in this state; `None` leaves the parts as they are.
    pub parts: Option<Vec<usize>>,
    pub section: Option<usize>,
    /// When the change happens; `None` means the next bar for parts and the section's exit timing for `section`.
    pub at: Option<Timing>,
    pub fade_beats: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub default: f32,
    pub targets: Vec<ParamTarget>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// Part volume in dB.
    Volume(usize),
    /// Cue low-pass cutoff in Hz.
    Lowpass,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParamTarget {
    pub target: Target,
    /// (x, y) points, x ascending.
    pub curve: Vec<(f32, f32)>,
}

impl ParamTarget {
    /// The curve's value at `x`, linear between points and flat beyond the ends.
    pub fn eval(&self, x: f32) -> f32 {
        eval_curve(&self.curve, x)
    }
}

/// A curve's value at `x`, linear between (x, y) points and flat beyond the ends.
pub fn eval_curve(c: &[(f32, f32)], x: f32) -> f32 {
    {
        if x <= c[0].0 {
            return c[0].1;
        }
        for w in c.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if x <= x1 {
                return if x1 > x0 { y0 + (y1 - y0) * (x - x0) / (x1 - x0) } else { y1 };
            }
        }
        c[c.len() - 1].1
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stinger {
    pub name: String,
    pub file: PathBuf,
    pub gain_db: f32,
    /// Bus to play on; `None` means the cue's bus. Stingers are never ducked by the cue's own `duck`.
    pub bus: Option<usize>,
}

impl Cue {
    /// A section by name, or by role as `@role`.
    pub fn section(&self, name: &str) -> Option<usize> {
        match name.strip_prefix('@') {
            Some(role) => self.sections.iter().position(|s| s.role.as_deref() == Some(role)),
            None => self.sections.iter().position(|s| s.name == name),
        }
    }
    /// The parts a name stands for: one part by name, or every part with a role as `@role` (maybe none).
    /// `None` for an unknown part name.
    pub fn parts_named(&self, name: &str) -> Option<Vec<usize>> {
        match name.strip_prefix('@') {
            Some(role) => Some(self.part_roles.iter().filter(|(_, r)| r == role).map(|(p, _)| *p).collect()),
            None => self.part(name).map(|p| vec![p]),
        }
    }
    pub fn part(&self, name: &str) -> Option<usize> {
        self.parts.iter().position(|p| p == name)
    }
    pub fn state(&self, name: &str) -> Option<usize> {
        self.states.iter().position(|s| s.name == name)
    }
    pub fn param(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|p| p.name == name)
    }
    pub fn stinger(&self, name: &str) -> Option<usize> {
        self.stingers.iter().position(|s| s.name == name)
    }
    pub fn meta(&self, key: &str) -> Option<&str> {
        self.meta.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Reads every cue in a KDL file. File paths in the cues are resolved against the file's folder.
pub fn read_file(path: &Path) -> Result<Project, LoadError> {
    let src = std::fs::read_to_string(path).map_err(|e| LoadError {
        file: path.to_path_buf(),
        line: 0,
        message: e.to_string(),
    })?;
    parse(&src, path)
}

/// Parses KDL text; `path` names the file in errors and anchors relative file paths.
pub fn parse(src: &str, path: &Path) -> Result<Project, LoadError> {
    let p = Parser { src, path, dir: path.parent().unwrap_or(Path::new("")) };
    let doc = KdlDocument::parse_v2(src).map_err(|e| {
        let d = e.diagnostics.first();
        LoadError {
            file: path.to_path_buf(),
            // kdl's span can start at the top of the document; its end is where the parser stopped.
            line: d.map_or(0, |d| p.line_at(d.span.offset() + d.span.len().saturating_sub(1))),
            message: d
                .and_then(|d| d.message.clone().or(d.label.clone()))
                .unwrap_or_else(|| "invalid KDL".into()),
        }
    })?;
    p.document(&doc)
}

struct Parser<'a> {
    src: &'a str,
    path: &'a Path,
    dir: &'a Path,
}

type R<T> = Result<T, LoadError>;

impl Parser<'_> {
    fn line_at(&self, offset: usize) -> usize {
        self.src[..offset.min(self.src.len())].matches('\n').count() + 1
    }

    fn err<T>(&self, node: &KdlNode, message: impl Into<String>) -> R<T> {
        Err(LoadError { file: self.path.to_path_buf(), line: self.line_at(node.span().offset()), message: message.into() })
    }

    fn document(&self, doc: &KdlDocument) -> R<Project> {
        let nodes = doc.nodes();
        let Some(head) = nodes.first().filter(|n| n.name().value() == "cuewerk") else {
            return Err(LoadError {
                file: self.path.to_path_buf(),
                line: 1,
                message: format!("the file must start with `cuewerk {VERSION}`"),
            });
        };
        match head.entry(0).and_then(|e| e.value().as_integer()) {
            Some(v) if v > VERSION => return self.err(head, format!("format version {v} is newer than this cuewerk ({VERSION})")),
            Some(v) if v >= 1 => {}
            _ => return self.err(head, "`cuewerk` needs a version number"),
        }
        let nodes = &nodes[1..];
        let mut pr = Project { buses: vec![], params: vec![], sounds: vec![], cues: vec![] };
        // Buses first, so anything can name any bus regardless of order.
        let bus_nodes: Vec<&KdlNode> = nodes.iter().filter(|n| n.name().value() == "bus").collect();
        for n in &bus_nodes {
            let name = self.arg_str(n, 0)?.to_string();
            if pr.bus(&name).is_some() {
                return self.err(n, format!("bus \"{name}\" is defined twice"));
            }
            pr.buses.push(Bus { name, send: None, volume_db: 0.0, effects: vec![] });
        }
        if pr.bus(MASTER).is_none() {
            pr.buses.push(Bus { name: MASTER.into(), send: None, volume_db: 0.0, effects: vec![] });
        }
        for (i, n) in bus_nodes.iter().enumerate() {
            self.bus(&mut pr, i, n)?;
        }
        self.check_bus_cycles(&pr, &bus_nodes)?;
        // Templates (REQ-MUSIC-008) are read into each cue that uses them; check their shape and chains here.
        let templates: Vec<&KdlNode> = nodes.iter().filter(|n| n.name().value() == "template").collect();
        for (i, t) in templates.iter().enumerate() {
            self.allow(t, &["use", "bus", "meter"])?;
            let name = self.arg_str(t, 0)?;
            if templates[..i].iter().any(|o| o.entry(0).and_then(|e| e.value().as_string()) == Some(name)) {
                return self.err(t, format!("template \"{name}\" is defined twice"));
            }
            for c in t.children().map_or(&[][..], |d| d.nodes()) {
                if !matches!(c.name().value(), "state" | "param" | "stinger") {
                    return self.err(c, format!("unknown node `{}` in a template (expected state, param or stinger)", c.name().value()));
                }
            }
            self.template_chain(&templates, t)?;
        }
        for n in nodes {
            match n.name().value() {
                "bus" | "template" => {}
                "param" => {
                    self.allow(n, &["default"])?;
                    let name = self.arg_str(n, 0)?.to_string();
                    if pr.param(&name).is_some() {
                        return self.err(n, format!("param \"{name}\" is defined twice"));
                    }
                    let default = match n.get("default") {
                        Some(v) => self.num(n, v, "default")? as f32,
                        None => 0.0,
                    };
                    let mut targets = vec![];
                    for t in n.children().map_or(&[][..], |d| d.nodes()) {
                        self.allow(t, &[])?;
                        let bus = self.bus_ref(&pr, t, &KdlValue::String(self.arg_str(t, 0)?.into()))?;
                        // `volume "bus"`, `lowpass "bus"` (its cutoff), or `effect "bus" "delay" "feedback"`.
                        let (name, value, skip) = match t.name().value() {
                            "volume" => {
                                targets.push((BusTarget::Volume(bus), self.curve(t, 1)?));
                                continue;
                            }
                            "lowpass" => ("lowpass", "cutoff", 1),
                            "effect" => (self.arg_str(t, 1)?, self.arg_str(t, 2)?, 3),
                            other => return self.err(t, format!("unknown param target `{other}` (expected volume, lowpass or effect)")),
                        };
                        let b = &pr.buses[bus];
                        let Some(fx) = b.effects.iter().position(|e| e.name() == name) else {
                            return self.err(t, format!("bus \"{}\" has no {name}", b.name));
                        };
                        let Some(&value) = b.effects[fx].moving().iter().find(|v| **v == value) else {
                            return self.err(t, format!("a param moves {name}'s {:?}, not `{value}`", b.effects[fx].moving()));
                        };
                        targets.push((BusTarget::Effect { bus, fx, value }, self.curve(t, skip)?));
                    }
                    pr.params.push(ProjectParam { name, default, targets });
                }
                "sound" => {
                    self.allow(n, &["gain", "bus", "near", "far", "order", "seed", "loop"])?;
                    let name = self.arg_str(n, 0)?.to_string();
                    if pr.sound(&name).is_some() {
                        return self.err(n, format!("sound \"{name}\" is defined twice"));
                    }
                    let bus = match n.get("bus") {
                        Some(v) => self.bus_ref(&pr, n, v)?,
                        None => pr.master(),
                    };
                    let near = match n.get("near") {
                        Some(v) => self.num(n, v, "near")? as f32,
                        None => 1.0,
                    };
                    let far = match n.get("far") {
                        Some(v) => Some(self.num(n, v, "far")? as f32),
                        None => None,
                    };
                    if near < 0.0 || far.is_some_and(|f| f <= near) {
                        return self.err(n, "need 0 <= near < far");
                    }
                    // One file as the second argument, or several as `file` children (variations, e.g. footsteps).
                    let mut files = vec![];
                    if n.entry(1).is_some_and(|e| e.name().is_none()) {
                        files.push(self.dir.join(self.arg_str(n, 1)?));
                    }
                    for c in n.children().map_or(&[][..], |d| d.nodes()) {
                        match c.name().value() {
                            "file" => {
                                self.allow(c, &[])?;
                                files.push(self.dir.join(self.arg_str(c, 0)?));
                            }
                            "gain" | "pitch" => {}
                            other => return self.err(c, format!("unknown node `{other}` in a sound (expected file, gain or pitch)")),
                        }
                    }
                    if files.is_empty() {
                        return self.err(n, "a sound needs a file: `sound \"name\" \"file.wav\"` or `file` children");
                    }
                    let order = match n.get("order").map(|v| v.as_string()) {
                        None | Some(Some("random")) => Order::Random,
                        Some(Some("sequence")) => Order::Sequence,
                        Some(Some("shuffle")) => Order::Shuffle,
                        _ => return self.err(n, "order is random, sequence or shuffle"),
                    };
                    let seed = match n.get("seed") {
                        Some(v) => Some(self.num(n, v, "seed")? as u64),
                        None => None,
                    };
                    let f = |r: (f64, f64)| (r.0 as f32, r.1 as f32);
                    let vary_gain_db = f(self.range(n, "gain", (0.0, 0.0))?);
                    let pitch = f(self.range(n, "pitch", (0.0, 0.0))?);
                    let looped = match n.get("loop") {
                        None => false,
                        Some(v) => v.as_bool().ok_or_else(|| self.err::<()>(n, "loop is #true or #false").unwrap_err())?,
                    };
                    pr.sounds.push(Sound { name, files, order, vary_gain_db, pitch, seed, bus, gain_db: self.gain(n)?, near, far, looped });
                }
                "cue" | "ambience" => {
                    let cue = if n.name().value() == "cue" { self.cue(n, &pr, &templates)? } else { self.ambience(n, &pr)? };
                    if pr.cue(&cue.name).is_some() {
                        return self.err(n, format!("cue \"{}\" is defined twice", cue.name));
                    }
                    pr.cues.push(cue);
                }
                other => return self.err(n, format!("unknown node `{other}` (expected cue, ambience, template, bus, param or sound)")),
            }
        }
        Ok(pr)
    }

    fn bus(&self, pr: &mut Project, i: usize, n: &KdlNode) -> R<()> {
        self.allow(n, &["send", "volume"])?;
        let send = match n.get("send") {
            Some(v) => Some(self.bus_ref(pr, n, v)?),
            None if pr.buses[i].name == MASTER => None,
            None => Some(pr.master()),
        };
        if send == Some(i) {
            return self.err(n, "a bus cannot send to itself");
        }
        let volume_db = match n.get("volume") {
            Some(v) => self.num(n, v, "volume")? as f32,
            None => 0.0,
        };
        let mut effects = vec![];
        for e in n.children().map_or(&[][..], |d| d.nodes()) {
            let f = |key: &str, default: f32| -> R<f32> {
                match e.get(key) {
                    Some(v) => Ok(self.num(e, v, key)? as f32),
                    None => Ok(default),
                }
            };
            effects.push(match e.name().value() {
                "compressor" => {
                    self.allow(e, &["sidechain", "threshold", "ratio", "attack", "release"])?;
                    let sidechain = match e.get("sidechain") {
                        Some(v) => Some(self.bus_ref(pr, e, v)?),
                        None => None,
                    };
                    let ratio = f("ratio", 2.0)?;
                    if ratio < 1.0 {
                        return self.err(e, "ratio must be at least 1");
                    }
                    Effect::Compressor { sidechain, threshold_db: f("threshold", -18.0)?, ratio, attack_ms: f("attack", 2.0)?, release_ms: f("release", 60.0)? }
                }
                name @ ("lowpass" | "highpass" | "lowshelf" | "highshelf" | "peak") => {
                    let kind = match name {
                        "lowpass" => FilterKind::Lowpass,
                        "highpass" => FilterKind::Highpass,
                        "lowshelf" => FilterKind::LowShelf,
                        "highshelf" => FilterKind::HighShelf,
                        _ => FilterKind::Peak,
                    };
                    let (freq, keys): (_, &[&str]) = match kind {
                        FilterKind::Lowpass => (f("cutoff", 20000.0)?, &["cutoff", "q"]),
                        FilterKind::Highpass => (f("cutoff", 20.0)?, &["cutoff", "q"]),
                        FilterKind::Peak => (f("freq", 1000.0)?, &["freq", "gain", "q"]),
                        _ => (f("freq", if name == "lowshelf" { 200.0 } else { 5000.0 })?, &["freq", "gain"]),
                    };
                    self.allow(e, keys)?;
                    let q = f("q", std::f32::consts::FRAC_1_SQRT_2)?;
                    if freq <= 0.0 || q <= 0.0 {
                        return self.err(e, "frequency and q must be above 0");
                    }
                    Effect::Filter { kind, freq_hz: freq, gain_db: f("gain", 0.0)?, q }
                }
                "delay" => {
                    self.allow(e, &["time", "feedback", "wet", "dry"])?;
                    let time_ms = f("time", 250.0)?;
                    if !(1.0..=crate::fx::MAX_DELAY_SECS * 1000.0).contains(&time_ms) {
                        return self.err(e, format!("time is 1 to {} ms", crate::fx::MAX_DELAY_SECS * 1000.0));
                    }
                    Effect::Delay { time_ms, feedback: f("feedback", 0.35)?.clamp(0.0, 0.95), wet: f("wet", 0.3)?, dry: f("dry", 1.0)? }
                }
                "distortion" => {
                    self.allow(e, &["drive", "mix"])?;
                    Effect::Distortion { drive_db: f("drive", 12.0)?, mix: f("mix", 1.0)? }
                }
                "bitcrush" => {
                    self.allow(e, &["bits", "rate", "mix"])?;
                    Effect::Bitcrush { bits: f("bits", 8.0)?, rate_hz: f("rate", 11025.0)?, mix: f("mix", 1.0)? }
                }
                name @ ("chorus" | "flanger") => {
                    let flanger = name == "flanger";
                    self.allow(e, if flanger { &["rate", "depth", "feedback", "mix"] } else { &["rate", "depth", "mix"] })?;
                    let depth_ms = f("depth", if flanger { 2.0 } else { 5.0 })?;
                    if !(0.0..=crate::fx::MAX_DEPTH_MS).contains(&depth_ms) {
                        return self.err(e, format!("depth is 0 to {} ms", crate::fx::MAX_DEPTH_MS));
                    }
                    let (rate_hz, mix) = (f("rate", if flanger { 0.25 } else { 0.8 })?, f("mix", 0.5)?);
                    if flanger {
                        Effect::Flanger { rate_hz, depth_ms, feedback: f("feedback", 0.5)?.clamp(-0.95, 0.95), mix }
                    } else {
                        Effect::Chorus { rate_hz, depth_ms, mix }
                    }
                }
                "reverb" => {
                    self.allow(e, &["room", "damping", "wet", "dry"])?;
                    Effect::Reverb { room: f("room", 0.5)?, damping: f("damping", 0.5)?, wet: f("wet", 0.2)?, dry: f("dry", 1.0)? }
                }
                "limiter" => {
                    self.allow(e, &["ceiling"])?;
                    Effect::Limiter { ceiling_db: f("ceiling", -0.3)? }
                }
                "spectrum" => {
                    self.allow(e, &[])?;
                    Effect::Spectrum
                }
                other => return self.err(
                    e,
                    format!("unknown effect `{other}` (expected compressor, lowpass, highpass, lowshelf, highshelf, peak, reverb, limiter, spectrum, delay, distortion, bitcrush, chorus or flanger)"),
                ),
            });
        }
        let b = &mut pr.buses[i];
        (b.send, b.volume_db, b.effects) = (send, volume_db, effects);
        Ok(())
    }

    /// Sends and sidechains must not loop: a bus is mixed after everything it hears.
    fn check_bus_cycles(&self, pr: &Project, nodes: &[&KdlNode]) -> R<()> {
        if bus_order(pr).is_none() {
            let n = nodes.first().copied();
            return match n {
                Some(n) => self.err(n, "buses send or sidechain in a loop"),
                None => Ok(()),
            };
        }
        Ok(())
    }

    fn bus_ref(&self, pr: &Project, n: &KdlNode, v: &KdlValue) -> R<usize> {
        let name = v.as_string().unwrap_or_default();
        match pr.bus(name) {
            Some(i) => Ok(i),
            None => self.err(n, format!("unknown bus \"{name}\"")),
        }
    }

    /// The templates `n` (a cue or template) uses through `use=`, farthest first; an error on an unknown name or a
    /// cycle.
    fn template_chain<'n>(&self, templates: &[&'n KdlNode], n: &'n KdlNode) -> R<Vec<&'n KdlNode>> {
        let mut chain: Vec<&KdlNode> = vec![];
        let mut at = n;
        while let Some(v) = at.get("use") {
            let Some(name) = v.as_string() else { return self.err(at, "use= names a template") };
            let Some(&t) = templates.iter().find(|t| t.entry(0).and_then(|e| e.value().as_string()) == Some(name)) else {
                return self.err(at, format!("unknown template \"{name}\""));
            };
            if std::ptr::eq(t, n) || chain.iter().any(|c| std::ptr::eq(*c, t)) {
                return self.err(at, format!("template \"{name}\" uses itself"));
            }
            chain.push(t);
            at = t;
        }
        chain.reverse();
        Ok(chain)
    }

    fn cue(&self, n: &KdlNode, pr: &Project, templates: &[&KdlNode]) -> R<Cue> {
        let mut cue = Cue {
            name: self.arg_str(n, 0)?.to_string(),
            bus: pr.master(),
            bpm: 0.0,
            meter: 4,
            meta: vec![],
            sections: vec![],
            parts: vec![],
            part_roles: vec![],
            states: vec![],
            params: vec![],
            stingers: vec![],
            scatters: vec![],
            seed: None,
            ambience: false,
            beds: vec![],
            start_state: None,
        };
        let chain = self.template_chain(templates, n)?;
        // A template's bus= and meter= first; the nearer template, then the cue itself, override them.
        for t in &chain {
            if let Some(v) = t.get("bus") {
                cue.bus = self.bus_ref(pr, t, v)?;
            }
            if let Some(v) = t.get("meter") {
                cue.meter = self.num(t, v, "meter")? as u32;
            }
        }
        for e in n.entries().iter().filter(|e| e.name().is_some()) {
            let key = e.name().unwrap().value();
            match key {
                "use" => {}
                "seed" => cue.seed = Some(self.num(n, e.value(), key)? as u64),
                "bpm" => cue.bpm = self.num(n, e.value(), key)?,
                "meter" => cue.meter = self.num(n, e.value(), key)? as u32,
                "bus" => cue.bus = self.bus_ref(pr, n, e.value())?,
                _ => cue.meta.push((key.to_string(), value_text(e.value()))),
            }
        }
        if cue.bpm.is_nan() || cue.bpm <= 0.0 {
            return self.err(n, "cue needs bpm > 0");
        }
        if cue.meter == 0 {
            return self.err(n, "meter must be at least 1");
        }
        let children: &[KdlNode] = n.children().map_or(&[], |d| d.nodes());
        // Sections first, so `next` and `section=` can name any section regardless of order.
        let mut nexts = vec![];
        for c in children.iter().filter(|c| c.name().value() == "section") {
            self.allow(c, &["next", "exit", "role"])?;
            let name = self.arg_str(c, 0)?.to_string();
            if name.starts_with('@') {
                return self.err(c, "names starting with @ are roles");
            }
            if cue.section(&name).is_some() {
                return self.err(c, format!("section \"{name}\" is defined twice"));
            }
            let role = match c.get("role") {
                None => None,
                Some(v) => {
                    let r = v.as_string().filter(|r| !r.is_empty() && !r.contains(',')).ok_or_else(|| self.err::<()>(c, "a section has one role=").unwrap_err())?;
                    if cue.sections.iter().any(|s| s.role.as_deref() == Some(r)) {
                        return self.err(c, format!("two sections have role \"{r}\""));
                    }
                    Some(r.to_string())
                }
            };
            let exit = match c.get("exit") {
                Some(v) => self.timing(c, v)?,
                None => Timing::End,
            };
            let mut s = Section { name, next: None, exit, files: vec![], markers: vec![], role };
            for p in c.children().map_or(&[][..], |d| d.nodes()) {
                match p.name().value() {
                    "part" => {
                        self.allow(p, &["gain", "role"])?;
                        let part = self.arg_str(p, 0)?;
                        if part.starts_with('@') {
                            return self.err(p, "names starting with @ are roles");
                        }
                        let idx = cue.part(part).unwrap_or_else(|| {
                            cue.parts.push(part.to_string());
                            cue.parts.len() - 1
                        });
                        if s.files.iter().any(|f| f.part == idx) {
                            return self.err(p, format!("part \"{part}\" appears twice in this section"));
                        }
                        if let Some(v) = p.get("role") {
                            let Some(roles) = v.as_string() else { return self.err(p, "role= is a string like \"rhythm,loud\"") };
                            for r in roles.split(',').map(str::trim).filter(|r| !r.is_empty()) {
                                if !cue.part_roles.iter().any(|(i, x)| *i == idx && x == r) {
                                    cue.part_roles.push((idx, r.to_string()));
                                }
                            }
                        }
                        s.files.push(PartFile { part: idx, file: self.dir.join(self.arg_str(p, 1)?), gain_db: self.gain(p)? });
                    }
                    "marker" => {
                        self.allow(p, &["bar"])?;
                        let bar = match p.get("bar") {
                            Some(v) => self.num(p, v, "bar")?,
                            None => return self.err(p, "marker needs bar="),
                        };
                        s.markers.push(Marker { name: self.arg_str(p, 0)?.to_string(), bar: bar as u32 });
                    }
                    other => return self.err(p, format!("unknown node `{other}` in a section (expected `part` or `marker`)")),
                }
            }
            if s.files.is_empty() {
                return self.err(c, "a section needs at least one part");
            }
            nexts.push((c, c.get("next")));
            cue.sections.push(s);
        }
        if cue.sections.is_empty() {
            return self.err(n, "a cue needs at least one section");
        }
        for (i, (c, next)) in nexts.into_iter().enumerate() {
            if let Some(v) = next {
                cue.sections[i].next = Some(self.section_ref(&cue, c, v)?);
            }
        }
        // Definitions from the farthest template to the cue itself: a nearer one replaces one of the same name.
        let mut sources: Vec<(&[KdlNode], bool)> = chain.iter().map(|t| (t.children().map_or(&[][..], |d| d.nodes()), true)).collect();
        sources.push((children, false));
        for (nodes, from_template) in sources {
            let mut seen: Vec<(&str, String)> = vec![];
            for c in nodes {
                let kind = c.name().value();
                if matches!(kind, "state" | "param" | "stinger") {
                    let name = self.arg_str(c, 0)?.to_string();
                    if seen.iter().any(|(k, n)| *k == kind && *n == name) {
                        return self.err(c, format!("{kind} \"{name}\" is defined twice"));
                    }
                    seen.push((kind, name));
                }
                let r = self.definition(&mut cue, c, pr);
                // A template's line is shared by many cues: say which cue it failed in.
                r.map_err(|mut e| {
                    if from_template {
                        e.message = format!("{} (in cue \"{}\")", e.message, cue.name);
                    }
                    e
                })?;
            }
        }
        Ok(cue)
    }

    /// One child of a cue or template, other than a section: a state, param, scatter or stinger. A state, param or
    /// stinger replaces one of the same name (from a template).
    fn definition(&self, cue: &mut Cue, c: &KdlNode, pr: &Project) -> R<()> {
        match c.name().value() {
            "section" => {}
            "state" => {
                self.allow(c, &["parts", "section", "at", "fade"])?;
                let name = self.arg_str(c, 0)?.to_string();
                let parts = match c.get("parts") {
                    Some(v) => Some(self.part_list(cue, c, v)?),
                    None => None,
                };
                let section = match c.get("section") {
                    Some(v) => Some(self.section_ref(cue, c, v)?),
                    None => None,
                };
                let at = match c.get("at") {
                    Some(v) => Some(self.timing(c, v)?),
                    None => None,
                };
                let fade_beats = match c.get("fade") {
                    Some(v) => self.num(c, v, "fade")?,
                    None => 0.0,
                };
                let st = State { name, parts, section, at, fade_beats };
                match cue.state(&st.name) {
                    Some(i) => cue.states[i] = st,
                    None => cue.states.push(st),
                }
            }
            "param" => {
                let p = self.param(cue, c)?;
                match cue.param(&p.name) {
                    Some(i) => cue.params[i] = p,
                    None => cue.params.push(p),
                }
            }
            "scatter" => self.scatter(cue, c)?,
            "stinger" => {
                self.allow(c, &["gain", "bus"])?;
                let name = self.arg_str(c, 0)?.to_string();
                let bus = match c.get("bus") {
                    Some(v) => Some(self.bus_ref(pr, c, v)?),
                    None => None,
                };
                let st = Stinger { name, file: self.dir.join(self.arg_str(c, 1)?), gain_db: self.gain(c)?, bus };
                match cue.stinger(&st.name) {
                    Some(i) => cue.stingers[i] = st,
                    None => cue.stingers.push(st),
                }
            }
            other => return self.err(c, format!("unknown node `{other}` in a cue")),
        }
        Ok(())
    }

    fn param(&self, cue: &Cue, c: &KdlNode) -> R<Param> {
        self.allow(c, &["default"])?;
        let name = self.arg_str(c, 0)?.to_string();
        let default = match c.get("default") {
            Some(v) => self.num(c, v, "default")? as f32,
            None => 0.0,
        };
        let mut targets = vec![];
        for t in c.children().map_or(&[][..], |d| d.nodes()) {
            self.allow(t, &[])?;
            match t.name().value() {
                "volume" => {
                    let part = self.arg_str(t, 0)?;
                    let Some(parts) = cue.parts_named(part) else { return self.err(t, format!("unknown part \"{part}\"")) };
                    let curve = self.curve(t, 1)?;
                    // `@role`: every part with the role, maybe none.
                    targets.extend(parts.into_iter().map(|i| ParamTarget { target: Target::Volume(i), curve: curve.clone() }));
                }
                "lowpass" => targets.push(ParamTarget { target: Target::Lowpass, curve: self.curve(t, 0)? }),
                other => return self.err(t, format!("unknown param target `{other}` (expected `volume` or `lowpass`)")),
            }
        }
        Ok(Param { name, default, targets })
    }

    /// Adds a new part named by `n`'s first argument; an error if the name is taken.
    fn new_part(&self, cue: &mut Cue, n: &KdlNode) -> R<usize> {
        let name = self.arg_str(n, 0)?;
        if cue.part(name).is_some() {
            return self.err(n, format!("\"{name}\" is defined twice"));
        }
        cue.parts.push(name.to_string());
        Ok(cue.parts.len() - 1)
    }

    /// Two numbers `lo hi` (lo <= hi) from a child node of `n` named `key`, or `default`.
    fn range(&self, n: &KdlNode, key: &str, default: (f64, f64)) -> R<(f64, f64)> {
        let Some(c) = n.children().and_then(|d| d.get(key)) else { return Ok(default) };
        self.allow(c, &[])?;
        let v = c.entries().iter().map(|e| self.num(c, e.value(), key)).collect::<R<Vec<_>>>()?;
        match v[..] {
            [x] => Ok((x, x)),
            [lo, hi] if lo <= hi => Ok((lo, hi)),
            _ => self.err(c, format!("`{key}` takes one number or a range `lo hi`")),
        }
    }

    fn scatter(&self, cue: &mut Cue, c: &KdlNode) -> R<()> {
        self.allow(c, &["at"])?;
        let at = match c.get("at") {
            Some(_) if cue.ambience => return self.err(c, "an ambience has no beat: put a scatter with `at` in a cue"),
            Some(v) => Some(self.timing(c, v)?),
            None => None,
        };
        let part = self.new_part(cue, c)?;
        let mut files = vec![];
        for f in c.children().map_or(&[][..], |d| d.nodes()) {
            match f.name().value() {
                "file" => {
                    self.allow(f, &[])?;
                    files.push(self.dir.join(self.arg_str(f, 0)?));
                }
                "interval" | "gain" | "pitch" | "pan" => {}
                other => return self.err(f, format!("unknown node `{other}` in a scatter (expected file, interval, gain, pitch or pan)")),
            }
        }
        if files.is_empty() {
            return self.err(c, "a scatter needs at least one `file`");
        }
        let interval = self.range(c, "interval", (1.0, 1.0))?;
        if interval.0 <= 0.0 {
            return self.err(c, "a scatter's interval must be above 0 seconds");
        }
        let f = |r: (f64, f64)| (r.0 as f32, r.1 as f32);
        let gain_db = f(self.range(c, "gain", (0.0, 0.0))?);
        let pitch = f(self.range(c, "pitch", (0.0, 0.0))?);
        let pan = f(self.range(c, "pan", (0.0, 0.0))?);
        if pan.0 < -1.0 || pan.1 > 1.0 {
            return self.err(c, "pan goes from -1 to 1");
        }
        cue.scatters.push(Scatter { part, files, interval, gain_db, pitch, pan, at });
        Ok(())
    }

    /// An `ambience` node: beds and scatters as parts of one silent, endless section counted in seconds.
    fn ambience(&self, n: &KdlNode, pr: &Project) -> R<Cue> {
        self.allow(n, &["bus", "seed", "state"])?;
        let mut cue = Cue {
            name: self.arg_str(n, 0)?.to_string(),
            bus: match n.get("bus") {
                Some(v) => self.bus_ref(pr, n, v)?,
                None => pr.master(),
            },
            bpm: 60.0,
            meter: 1,
            meta: vec![],
            sections: vec![Section { name: "_".into(), next: Some(0), exit: Timing::Now, files: vec![], markers: vec![], role: None }],
            parts: vec![],
            part_roles: vec![],
            states: vec![],
            params: vec![],
            stingers: vec![],
            scatters: vec![],
            seed: match n.get("seed") {
                Some(v) => Some(self.num(n, v, "seed")? as u64),
                None => None,
            },
            ambience: true,
            beds: vec![],
            start_state: None,
        };
        let children: &[KdlNode] = n.children().map_or(&[], |d| d.nodes());
        // Layers first, so states and params can name any of them.
        for c in children {
            match c.name().value() {
                "bed" => {
                    self.allow(c, &["gain"])?;
                    let part = self.new_part(&mut cue, c)?;
                    cue.beds.push(Bed { part, file: self.dir.join(self.arg_str(c, 1)?), gain_db: self.gain(c)? });
                }
                "scatter" => self.scatter(&mut cue, c)?,
                "state" | "param" => {}
                other => return self.err(c, format!("unknown node `{other}` in an ambience (expected bed, scatter, state or param)")),
            }
        }
        if cue.parts.is_empty() {
            return self.err(n, "an ambience needs at least one bed or scatter");
        }
        for c in children {
            match c.name().value() {
                "state" => {
                    self.allow(c, &["play", "fade"])?;
                    let name = self.arg_str(c, 0)?.to_string();
                    if cue.state(&name).is_some() {
                        return self.err(c, format!("state \"{name}\" is defined twice"));
                    }
                    let parts = match c.get("play") {
                        Some(v) => self.part_list(&cue, c, v)?,
                        None => return self.err(c, "an ambience state needs play=\"bed,scatter,...\""),
                    };
                    let fade_beats = match c.get("fade") {
                        Some(v) => self.num(c, v, "fade")?,
                        None => 0.0,
                    };
                    cue.states.push(State { name, parts: Some(parts), section: None, at: Some(Timing::Now), fade_beats });
                }
                "param" => {
                    let p = self.param(&cue, c)?;
                    if cue.param(&p.name).is_some() {
                        return self.err(c, format!("param \"{}\" is defined twice", p.name));
                    }
                    cue.params.push(p);
                }
                _ => {}
            }
        }
        if let Some(v) = n.get("state") {
            let name = v.as_string().unwrap_or_default();
            cue.start_state = Some(cue.state(name).ok_or_else(|| self.err::<()>(n, format!("unknown state \"{name}\"")).unwrap_err())?);
        }
        Ok(cue)
    }

    fn allow(&self, n: &KdlNode, keys: &[&str]) -> R<()> {
        for e in n.entries() {
            if let Some(k) = e.name()
                && !keys.contains(&k.value())
            {
                return self.err(n, format!("unknown property `{}` on `{}`", k.value(), n.name().value()));
            }
        }
        Ok(())
    }

    fn arg_str<'n>(&self, n: &'n KdlNode, i: usize) -> R<&'n str> {
        match n.entry(i).map(|e| e.value()) {
            Some(KdlValue::String(s)) => Ok(s),
            _ => self.err(n, format!("`{}` needs a string as argument {}", n.name().value(), i + 1)),
        }
    }

    fn num(&self, n: &KdlNode, v: &KdlValue, what: &str) -> R<f64> {
        match v {
            KdlValue::Integer(i) => Ok(*i as f64),
            KdlValue::Float(f) => Ok(*f),
            _ => self.err(n, format!("`{what}` must be a number")),
        }
    }

    fn gain(&self, n: &KdlNode) -> R<f32> {
        Ok(match n.get("gain") {
            Some(v) => self.num(n, v, "gain")? as f32,
            None => 0.0,
        })
    }

    fn timing(&self, n: &KdlNode, v: &KdlValue) -> R<Timing> {
        match v.as_string().and_then(Timing::parse) {
            Some(t) => Ok(t),
            None => self.err(n, "timing must be now, beat, bar, end or \"every N\""),
        }
    }

    fn section_ref(&self, cue: &Cue, n: &KdlNode, v: &KdlValue) -> R<usize> {
        let name = v.as_string().unwrap_or_default();
        match (cue.section(name), name.strip_prefix('@')) {
            (Some(i), _) => Ok(i),
            (None, Some(role)) => self.err(n, format!("no section has role \"{role}\"")),
            (None, None) => self.err(n, format!("unknown section \"{name}\"")),
        }
    }

    fn part_list(&self, cue: &Cue, n: &KdlNode, v: &KdlValue) -> R<Vec<usize>> {
        let Some(s) = v.as_string() else { return self.err(n, "parts must be a string like \"drums,bass\"") };
        let mut out = vec![];
        for p in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match cue.parts_named(p) {
                Some(ps) => out.extend(ps.into_iter().filter(|i| !out.contains(i)).collect::<Vec<_>>()),
                None => return self.err(n, format!("unknown part \"{p}\"")),
            }
        }
        Ok(out)
    }

    /// Reads `x y x y ...` arguments after the first `skip` ones.
    fn curve(&self, n: &KdlNode, skip: usize) -> R<Vec<(f32, f32)>> {
        let nums = n.entries().iter().filter(|e| e.name().is_none()).skip(skip)
            .map(|e| self.num(n, e.value(), "curve point").map(|v| v as f32))
            .collect::<R<Vec<_>>>()?;
        if nums.len() < 2 || nums.len() % 2 != 0 {
            return self.err(n, "a curve needs pairs of numbers: x y x y ...");
        }
        let pts: Vec<_> = nums.chunks(2).map(|c| (c[0], c[1])).collect();
        if pts.windows(2).any(|w| w[1].0 < w[0].0) {
            return self.err(n, "curve points must go up in x");
        }
        Ok(pts)
    }
}

/// Buses in mixing order: each after every bus that sends to it or keys its compressor. `None` on a loop.
pub fn bus_order(pr: &Project) -> Option<Vec<usize>> {
    let n = pr.buses.len();
    // deps[b]: buses that must be mixed before b.
    let mut deps = vec![vec![]; n];
    for (i, b) in pr.buses.iter().enumerate() {
        if let Some(s) = b.send {
            deps[s].push(i);
        }
        for e in &b.effects {
            if let Effect::Compressor { sidechain: Some(k), .. } = e
                && *k != i
            {
                deps[i].push(*k);
            }
        }
    }
    let mut order = vec![];
    let mut state = vec![0u8; n]; // 0 new, 1 visiting, 2 done
    fn visit(b: usize, deps: &[Vec<usize>], state: &mut [u8], order: &mut Vec<usize>) -> bool {
        match state[b] {
            2 => return true,
            1 => return false,
            _ => {}
        }
        state[b] = 1;
        for &d in &deps[b] {
            if !visit(d, deps, state, order) {
                return false;
            }
        }
        state[b] = 2;
        order.push(b);
        true
    }
    for b in 0..n {
        if !visit(b, &deps, &mut state, &mut order) {
            return None;
        }
    }
    Some(order)
}

fn value_text(v: &KdlValue) -> String {
    match v {
        KdlValue::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKYLINE: &str = r#"
cuewerk 1
cue "skyline" bpm=128 meter=4 key="A" title="Skyline" {
    section "intro" next="loop" { part "all" "skyline_intro.wav" }
    section "loop" next="loop" { part "all" "skyline_loop.wav" }
    section "outro" { part "all" "skyline_outro.wav" }
    state "command" parts="all"
    state "player" parts="all"
    state "enemy" parts="all"
    state "won" section="outro"
}
"#;

    #[test]
    fn reads_a_layered_song() {
        let cues = parse(SKYLINE, Path::new("music/skyline.kdl")).unwrap().cues;
        let c = &cues[0];
        assert_eq!((c.name.as_str(), c.bpm, c.meter), ("skyline", 128.0, 4));
        assert_eq!(c.meta("title"), Some("Skyline"));
        assert_eq!(c.sections.iter().map(|s| s.next).collect::<Vec<_>>(), [Some(1), Some(1), None]);
        assert_eq!(c.sections[2].files[0].file, Path::new("music/skyline_outro.wav"));
        assert_eq!(c.states[3].section, Some(2));
        assert_eq!(c.states[0].at, None);
    }

    #[test]
    fn errors_name_file_line_and_reason() {
        let src = "cuewerk 1\ncue \"a\" bpm=120 {\n    section \"x\" next=\"nope\" { part \"p\" \"p.wav\" }\n}\n";
        let e = parse(src, Path::new("a.kdl")).unwrap_err();
        assert_eq!(e.to_string(), "a.kdl:3: unknown section \"nope\"");
        let e = parse("cuewerk 1\ncue \"a\" bpm=120 {\n  section \"x\" {\n", Path::new("b.kdl")).unwrap_err();
        assert_eq!((e.file.as_path(), e.line > 0), (Path::new("b.kdl"), true));
        // A KDL syntax error names its own line, not the first.
        let e = parse("cuewerk 1\ncue \"a\" bpm=120 nope= {\n}\n", Path::new("c.kdl")).unwrap_err();
        assert_eq!(e.line, 2, "{e}");
    }

    #[test]
    fn newer_version_is_an_error() {
        let e = parse("cuewerk 2\n", Path::new("a.kdl")).unwrap_err();
        assert!(e.message.contains("newer"), "{e}");
    }

    #[test]
    fn unknown_property_is_an_error() {
        let e = parse("cuewerk 1\ncue \"a\" bpm=120 { section \"x\" { part \"p\" \"p.wav\" gian=-3 } }", Path::new("a.kdl")).unwrap_err();
        assert!(e.message.contains("gian"), "{e}");
    }

    #[test]
    fn buses_resolve_and_order() {
        let src = r#"cuewerk 1
bus "Music" { compressor sidechain="SFX"; lowpass }
bus "Room" send="SFX" { reverb }
bus "SFX"
param "far" { lowpass "Music" 0 20000 1 200 }
sound "click" "c.wav" bus="SFX"
cue "a" bpm=120 bus="Music" { section "x" { part "p" "p.wav" }; stinger "s" "s.wav" bus="SFX" }
"#;
        let pr = parse(src, Path::new("a.kdl")).unwrap();
        let (music, room, sfx, master) = (0, 1, 2, 3);
        assert_eq!(pr.buses.iter().map(|b| b.send).collect::<Vec<_>>(), [Some(master), Some(sfx), Some(master), None]);
        let order = bus_order(&pr).unwrap();
        let at = |b| order.iter().position(|&x| x == b).unwrap();
        assert!(at(room) < at(sfx) && at(sfx) < at(music) && at(music) < at(master));
        assert_eq!((pr.cues[0].bus, pr.cues[0].stingers[0].bus, pr.sounds[0].bus), (music, Some(sfx), sfx));
        let e = parse(r#"cuewerk 1; bus "A" send="B"; bus "B" send="A""#, Path::new("l.kdl")).unwrap_err();
        assert!(e.message.contains("loop"), "{e}");
        let e = parse(r#"cuewerk 1; param "p" { lowpass "Master" 0 1 1 2 }"#, Path::new("l.kdl")).unwrap_err();
        assert!(e.message.contains("no lowpass"), "{e}");
    }

    #[test]
    fn timings_and_curves() {
        assert_eq!(Timing::parse("every 4"), Some(Timing::Every(4)));
        assert_eq!(Timing::parse("every:2"), Some(Timing::Every(2)));
        assert_eq!(Timing::parse("every 0"), None);
        let t = ParamTarget { target: Target::Lowpass, curve: vec![(0.0, 100.0), (0.5, 200.0), (1.0, 0.0)] };
        assert_eq!([t.eval(-1.0), t.eval(0.25), t.eval(0.75), t.eval(2.0)], [100.0, 150.0, 100.0, 0.0]);
    }

    #[test]
    fn params_move_named_effect_values() {
        let src = |t: &str| format!("cuewerk 1\nbus \"FX\" {{ highpass; delay time=100 }}\nparam \"p\" {{ {t} }}\n");
        let pr = parse(&src(r#"effect "FX" "delay" "feedback" 0 0 1 0.8"#), Path::new("a.kdl")).unwrap();
        assert_eq!(pr.params[0].targets[0].0, BusTarget::Effect { bus: 0, fx: 1, value: "feedback" });
        for (bad, says) in [(r#"lowpass "FX" 0 1 1 2"#, "no lowpass"), (r#"effect "FX" "delay" "q" 0 1 1 2"#, "not `q`")] {
            let e = parse(&src(bad), Path::new("a.kdl")).err().unwrap();
            assert!(e.message.contains(says), "{}", e.message);
        }
    }
}
