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
//! Unknown properties on `cue` are kept as metadata for the game; anything else unknown is an error.

use std::fmt;
use std::path::{Path, PathBuf};

use kdl::{KdlDocument, KdlNode, KdlValue};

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

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub name: String,
    pub bpm: f64,
    pub meter: u32,
    /// Unknown `cue` properties, for the game (title, key, ...).
    pub meta: Vec<(String, String)>,
    pub sections: Vec<Section>,
    /// Part names across all sections; `PartFile::part` indexes this.
    pub parts: Vec<String>,
    pub states: Vec<State>,
    pub params: Vec<Param>,
    pub stingers: Vec<Stinger>,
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
        let c = &self.curve;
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
}

impl Cue {
    pub fn section(&self, name: &str) -> Option<usize> {
        self.sections.iter().position(|s| s.name == name)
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
pub fn read_file(path: &Path) -> Result<Vec<Cue>, LoadError> {
    let src = std::fs::read_to_string(path).map_err(|e| LoadError {
        file: path.to_path_buf(),
        line: 0,
        message: e.to_string(),
    })?;
    parse(&src, path)
}

/// Parses KDL text; `path` names the file in errors and anchors relative file paths.
pub fn parse(src: &str, path: &Path) -> Result<Vec<Cue>, LoadError> {
    let p = Parser { src, path, dir: path.parent().unwrap_or(Path::new("")) };
    let doc = KdlDocument::parse_v2(src).map_err(|e| {
        let d = e.diagnostics.first();
        LoadError {
            file: path.to_path_buf(),
            line: d.map_or(0, |d| p.line_at(d.span.offset())),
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

    fn document(&self, doc: &KdlDocument) -> R<Vec<Cue>> {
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
        let mut cues = Vec::new();
        for n in &nodes[1..] {
            match n.name().value() {
                "cue" => {
                    let cue = self.cue(n)?;
                    if cues.iter().any(|c: &Cue| c.name == cue.name) {
                        return self.err(n, format!("cue \"{}\" is defined twice", cue.name));
                    }
                    cues.push(cue);
                }
                other => return self.err(n, format!("unknown node `{other}` (expected `cue`)")),
            }
        }
        Ok(cues)
    }

    fn cue(&self, n: &KdlNode) -> R<Cue> {
        let mut cue = Cue {
            name: self.arg_str(n, 0)?.to_string(),
            bpm: 0.0,
            meter: 4,
            meta: vec![],
            sections: vec![],
            parts: vec![],
            states: vec![],
            params: vec![],
            stingers: vec![],
        };
        for e in n.entries().iter().filter(|e| e.name().is_some()) {
            let key = e.name().unwrap().value();
            match key {
                "bpm" => cue.bpm = self.num(n, e.value(), key)?,
                "meter" => cue.meter = self.num(n, e.value(), key)? as u32,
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
            self.allow(c, &["next", "exit"])?;
            let name = self.arg_str(c, 0)?.to_string();
            if cue.section(&name).is_some() {
                return self.err(c, format!("section \"{name}\" is defined twice"));
            }
            let exit = match c.get("exit") {
                Some(v) => self.timing(c, v)?,
                None => Timing::End,
            };
            let mut s = Section { name, next: None, exit, files: vec![], markers: vec![] };
            for p in c.children().map_or(&[][..], |d| d.nodes()) {
                match p.name().value() {
                    "part" => {
                        self.allow(p, &["gain"])?;
                        let part = self.arg_str(p, 0)?;
                        let idx = cue.part(part).unwrap_or_else(|| {
                            cue.parts.push(part.to_string());
                            cue.parts.len() - 1
                        });
                        if s.files.iter().any(|f| f.part == idx) {
                            return self.err(p, format!("part \"{part}\" appears twice in this section"));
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
        for c in children {
            match c.name().value() {
                "section" => {}
                "state" => {
                    self.allow(c, &["parts", "section", "at", "fade"])?;
                    let name = self.arg_str(c, 0)?.to_string();
                    if cue.state(&name).is_some() {
                        return self.err(c, format!("state \"{name}\" is defined twice"));
                    }
                    let parts = match c.get("parts") {
                        Some(v) => Some(self.part_list(&cue, c, v)?),
                        None => None,
                    };
                    let section = match c.get("section") {
                        Some(v) => Some(self.section_ref(&cue, c, v)?),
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
                    cue.states.push(State { name, parts, section, at, fade_beats });
                }
                "param" => {
                    self.allow(c, &["default"])?;
                    let name = self.arg_str(c, 0)?.to_string();
                    if cue.param(&name).is_some() {
                        return self.err(c, format!("param \"{name}\" is defined twice"));
                    }
                    let default = match c.get("default") {
                        Some(v) => self.num(c, v, "default")? as f32,
                        None => 0.0,
                    };
                    let mut targets = vec![];
                    for t in c.children().map_or(&[][..], |d| d.nodes()) {
                        self.allow(t, &[])?;
                        let (target, skip) = match t.name().value() {
                            "volume" => {
                                let part = self.arg_str(t, 0)?;
                                match cue.part(part) {
                                    Some(i) => (Target::Volume(i), 1),
                                    None => return self.err(t, format!("unknown part \"{part}\"")),
                                }
                            }
                            "lowpass" => (Target::Lowpass, 0),
                            other => return self.err(t, format!("unknown param target `{other}` (expected `volume` or `lowpass`)")),
                        };
                        targets.push(ParamTarget { target, curve: self.curve(t, skip)? });
                    }
                    cue.params.push(Param { name, default, targets });
                }
                "stinger" => {
                    self.allow(c, &["gain"])?;
                    let name = self.arg_str(c, 0)?.to_string();
                    if cue.stinger(&name).is_some() {
                        return self.err(c, format!("stinger \"{name}\" is defined twice"));
                    }
                    cue.stingers.push(Stinger { name, file: self.dir.join(self.arg_str(c, 1)?), gain_db: self.gain(c)? });
                }
                other => return self.err(c, format!("unknown node `{other}` in a cue")),
            }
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
        match cue.section(name) {
            Some(i) => Ok(i),
            None => self.err(n, format!("unknown section \"{name}\"")),
        }
    }

    fn part_list(&self, cue: &Cue, n: &KdlNode, v: &KdlValue) -> R<Vec<usize>> {
        let Some(s) = v.as_string() else { return self.err(n, "parts must be a string like \"drums,bass\"") };
        s.split(',').map(str::trim).filter(|p| !p.is_empty()).map(|p| match cue.part(p) {
            Some(i) => Ok(i),
            None => self.err(n, format!("unknown part \"{p}\"")),
        }).collect()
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
// rhythema's static_skyline_128.song (4/4: intro 4 bars, loop 40 bars, outro 4 bars)
cue "static_skyline_128" bpm=128 meter=4 key="A" title="Static Skyline 128" {
    section "intro" next="loop" { part "all" "static_skyline_128_intro.wav" }
    section "loop" next="loop" { part "all" "static_skyline_128_loop.wav" }
    section "outro" { part "all" "static_skyline_128_outro.wav" }
    state "command" parts="all"
    state "player" parts="all"
    state "enemy" parts="all"
    state "won" section="outro"
}
"#;

    #[test]
    fn reads_rhythema_song() {
        let cues = parse(SKYLINE, Path::new("music/skyline.kdl")).unwrap();
        let c = &cues[0];
        assert_eq!((c.name.as_str(), c.bpm, c.meter), ("static_skyline_128", 128.0, 4));
        assert_eq!(c.meta("title"), Some("Static Skyline 128"));
        assert_eq!(c.sections.iter().map(|s| s.next).collect::<Vec<_>>(), [Some(1), Some(1), None]);
        assert_eq!(c.sections[2].files[0].file, Path::new("music/static_skyline_128_outro.wav"));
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
    fn timings_and_curves() {
        assert_eq!(Timing::parse("every 4"), Some(Timing::Every(4)));
        assert_eq!(Timing::parse("every:2"), Some(Timing::Every(2)));
        assert_eq!(Timing::parse("every 0"), None);
        let t = ParamTarget { target: Target::Lowpass, curve: vec![(0.0, 100.0), (0.5, 200.0), (1.0, 0.0)] };
        assert_eq!([t.eval(-1.0), t.eval(0.25), t.eval(0.75), t.eval(2.0)], [100.0, 150.0, 100.0, 0.0]);
    }
}
