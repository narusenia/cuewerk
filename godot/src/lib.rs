//! Godot binding (REQ-BIND-001): a `Cuewerk` node that plays cues through Godot's mixer.
//!
//! The node's audio goes out through an `AudioStreamPlayer` child on the Godot bus named by `output`, or straight
//! to the OS device when `device` is set. cuewerk mixes its own buses inside; Godot only sees one stereo stream
//! (ADR-0002, ADR-0003).
//! Events become signals when they are heard, carrying the heard time they happened at.

mod gizmos;
mod scene;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use cuewerk::clip::{Library, Worker};
use cuewerk::engine::{self, Controller, Engine, Event, EventKind, LoadedCue, LoadedProject};
use cuewerk::Timing;
use godot::classes::{AudioServer, AudioStream, AudioStreamPlayback, AudioStreamPlayer, IAudioStream, IAudioStreamPlayback, INode, Node, ProjectSettings};
use godot::classes::native::AudioFrame;
use godot_core::meta::RawPtr;
use godot::prelude::*;

pub use scene::{CuewerkCue, CuewerkListener3D, CuewerkPlayer, CuewerkSpeaker3D, CuewerkWait, CuewerkZone3D};

struct CuewerkExtension;

/// Project setting naming the project file the `Cuewerk` node loads and the editor's name pickers read.
pub const PROJECT_SETTING: &str = "cuewerk/project";

#[gdextension]
unsafe impl ExtensionLibrary for CuewerkExtension {
    fn on_stage_init(stage: InitStage) {
        if stage == InitStage::Scene {
            let mut ps = ProjectSettings::singleton();
            if !ps.has_setting(PROJECT_SETTING) {
                ps.set_setting(PROJECT_SETTING, &GString::new().to_variant());
            }
            ps.set_initial_value(PROJECT_SETTING, &GString::new().to_variant());
            ps.set_as_basic(PROJECT_SETTING, true);
            let info = vdict! {
                "name" => PROJECT_SETTING,
                "type" => VariantType::STRING.ord(),
                "hint" => godot::register::info::PropertyHint::FILE.ord(),
                "hint_string" => "*.kdl,*.cwp",
            };
            ps.add_property_info(&info);
        }
    }
}

thread_local! {
    /// The `Cuewerk` node helpers talk to (main thread only).
    static INSTANCE: RefCell<Option<Gd<Cuewerk>>> = const { RefCell::new(None) };
}

/// The stream Godot plays; hands its engine to the one playback it makes.
#[derive(GodotClass)]
#[class(base = AudioStream, no_init)]
pub struct CuewerkStream {
    engine: Mutex<Option<Engine>>,
    base: Base<AudioStream>,
}

#[godot_api]
impl IAudioStream for CuewerkStream {
    fn instantiate_playback(&self) -> Option<Gd<AudioStreamPlayback>> {
        let engine = self.engine.lock().unwrap().take();
        if engine.is_none() {
            godot_error!("cuewerk: the stream was already instantiated once");
        }
        Some(Gd::from_init_fn(|base| CuewerkPlayback { engine, playing: false, base }).upcast())
    }
}

#[derive(GodotClass)]
#[class(base = AudioStreamPlayback, no_init)]
pub struct CuewerkPlayback {
    engine: Option<Engine>,
    playing: bool,
    base: Base<AudioStreamPlayback>,
}

#[godot_api]
impl IAudioStreamPlayback for CuewerkPlayback {
    fn start(&mut self, _from_pos: f64) {
        self.playing = true;
    }
    fn stop(&mut self) {
        self.playing = false;
    }
    fn is_playing(&self) -> bool {
        self.playing
    }
    fn get_playback_position(&self) -> f64 {
        0.0
    }
    unsafe fn mix_rawptr(&mut self, buffer: RawPtr<*mut AudioFrame>, _rate_scale: f32, frames: i32) -> i32 {
        // SAFETY: Godot passes `frames` AudioFrames ({left, right} f32, repr(C)), i.e. frames * 2 floats.
        let out = unsafe { std::slice::from_raw_parts_mut(buffer.ptr() as *mut f32, frames as usize * 2) };
        match &mut self.engine {
            Some(e) => e.render(out),
            None => out.fill(0.0),
        }
        frames
    }
}

/// Plays cuewerk projects. Call `load_project`, then `play` cues and drive them by state, param or direct calls.
#[derive(GodotClass)]
#[class(base = Node)]
pub struct Cuewerk {
    /// Godot bus the mix goes out on.
    #[export]
    output: StringName,
    /// Play straight to the OS default device instead of through Godot's mixer (read when the node is ready).
    #[export]
    device: bool,
    /// Frames per device callback when `device` is set; 0 keeps the OS default. 128 or 256 is a good start.
    #[export]
    device_buffer: i32,
    /// With `device` on Windows, take the device alone (WASAPI exclusive mode): about 6 ms instead of about 31 ms,
    /// while other applications' sound is held off. Falls back to shared mode if refused.
    #[export]
    device_exclusive: bool,
    /// Reload the project when its KDL or a sound file is saved (REQ-DATA-003). On by default in debug builds.
    #[export]
    hot_reload: bool,
    /// Project file to load when the node starts; empty uses the project setting `cuewerk/project`.
    #[export(file = "*.kdl,*.cwp")]
    project_file: GString,
    listener: Vector3,
    /// Player objects from `play_cue`, by player id, for their signals.
    players: HashMap<u32, Gd<CuewerkPlayer>>,

    hot: Option<cuewerk::reload::HotReload>,
    device_output: Option<cuewerk::device::Output>,
    ctl: Option<Controller>,
    lib: Option<Arc<Library>>,
    _worker: Option<Worker>,
    project: Option<Arc<LoadedProject>>,
    cues: HashMap<u32, Arc<LoadedCue>>,
    pending: Vec<Event>,
    base: Base<Node>,
}

#[godot_api]
impl INode for Cuewerk {
    fn init(base: Base<Node>) -> Self {
        Cuewerk {
            output: "Master".into(),
            device: false,
            device_buffer: 0,
            device_exclusive: false,
            hot_reload: godot::classes::Os::singleton().is_debug_build(),
            project_file: GString::new(),
            listener: Vector3::ZERO,
            players: HashMap::new(),

            hot: None,
            device_output: None,
            ctl: None,
            lib: None,
            _worker: None,
            project: None,
            cues: HashMap::new(),
            pending: vec![],
            base,
        }
    }

    fn ready(&mut self) {
        let me = self.to_gd();
        INSTANCE.with_borrow_mut(|i| {
            if i.as_ref().is_none_or(|g| !g.is_instance_valid()) {
                *i = Some(me);
            }
        });
        self.ensure();
    }

    fn exit_tree(&mut self) {
        let me = self.to_gd();
        INSTANCE.with_borrow_mut(|i| {
            if i.as_ref() == Some(&me) {
                *i = None;
            }
        });
    }

    fn process(&mut self, _delta: f64) {
        let Some(ctl) = &mut self.ctl else { return };
        if self.hot_reload
            && let (Some(hot), Some(lib)) = (&mut self.hot, &self.lib)
            && let Some(r) = hot.check(lib, ctl)
        {
            let error = match r {
                Ok(p) => {
                    for c in self.cues.values_mut() {
                        if let Some(n) = p.cue(&c.def.name) {
                            *c = Arc::clone(n);
                        }
                    }
                    self.project = Some(p);
                    GString::new()
                }
                Err(e) => {
                    godot_warn!("cuewerk: reload failed, the old content plays on: {e}");
                    GString::from(&e)
                }
            };
            self.base_mut().emit_signal("reloaded", &[error.to_variant()]);
        }
        let Some(ctl) = &mut self.ctl else { return };
        ctl.clock.output_latency = match &self.device_output {
            Some(out) => out.latency(),
            None => AudioServer::singleton().get_output_latency(),
        };
        self.pending.extend(ctl.poll());
        let now = ctl.clock.heard_time();
        let rate = ctl.clock.rate() as f64;
        let due: Vec<Event> = self.pending.iter().filter(|e| e.frame as f64 / rate <= now).copied().collect();
        self.pending.retain(|e| e.frame as f64 / rate > now);
        for e in due {
            self.emit(e, rate);
        }
    }
}

#[godot_api]
impl Cuewerk {
    /// A beat was heard; `beat` counts from 0 at the cue start. `time` is when, on the `heard_time()` scale.
    #[signal]
    fn beat(player: i64, beat: i64, time: f64);
    #[signal]
    fn bar(player: i64, bar: i64, time: f64);
    #[signal]
    fn section(player: i64, section: GString, time: f64);
    #[signal]
    fn marker(player: i64, marker: GString, time: f64);
    /// A section switch was scheduled for the head of `bar` (from `go`, `go_after` or a state).
    #[signal]
    fn scheduled(player: i64, section: GString, bar: i64);
    #[signal]
    fn due(player: i64, token: i64, time: f64);
    #[signal]
    fn ended(player: i64);
    /// The project was reloaded after a save (`hot_reload`); `error` is "" or why the old content plays on.
    #[signal]
    fn reloaded(error: GString);
    /// A sound from `play_sound` or `play_sound_at` ended or was stopped.
    #[signal]
    fn sound_ended(id: i64);

    /// The `Cuewerk` node in use: the first one that entered the tree, or else a new one, added to the scene root
    /// and loading the project setting `cuewerk/project`. Speakers, listeners, cues and zones use it.
    #[func]
    pub fn instance() -> Gd<Cuewerk> {
        if let Some(g) = Self::existing() {
            return g;
        }
        let tree = godot::classes::Engine::singleton().get_main_loop().and_then(|l| l.try_cast::<godot::classes::SceneTree>().ok());
        // A node placed in the scene but not ready yet (scene objects may ask first): use it, not a second engine.
        if let Some(found) = tree.as_ref().and_then(|t| t.get_root()).and_then(|r| r.find_children_ex("*").type_("Cuewerk").owned(false).done().iter_shared().next())
            && let Ok(mut cw) = found.try_cast::<Cuewerk>()
        {
            INSTANCE.with_borrow_mut(|i| *i = Some(cw.clone()));
            cw.bind_mut().ensure();
            return cw;
        }
        let mut cw = Cuewerk::new_alloc();
        cw.set_name("Cuewerk");
        cw.bind_mut().ensure();
        INSTANCE.with_borrow_mut(|i| *i = Some(cw.clone()));
        if let Some(tree) = tree
            && let Some(mut root) = tree.get_root()
        {
            root.call_deferred("add_child", &[cw.to_variant()]);
        }
        cw
    }

    /// Starts a cue or ambience and returns its player object (signals and calls without ids), or null.
    #[func]
    pub fn play_cue(&mut self, cue: GString) -> Option<Gd<CuewerkPlayer>> {
        let id = self.play(cue);
        if id < 0 {
            return None;
        }
        let p = CuewerkPlayer::new(id as u32, self.to_gd());
        self.players.insert(id as u32, p.clone());
        Some(p)
    }

    /// Stops a sound from `play_sound` or `play_sound_at`, fading out over `fade_secs`; looping sounds play until
    /// stopped.
    #[func]
    pub fn stop_sound(&mut self, id: i64, #[opt(default = 0.05)] fade_secs: f64) -> bool {
        self.call(|c| c.stop_sound(id as u32, fade_secs))
    }

    /// Sets the key for cwpacks encrypted with a key (32 bytes; empty clears it). Call it before `load_project`.
    #[func]
    fn set_pack_key(&mut self, key: PackedByteArray) -> bool {
        let Some(lib) = &self.lib else { return false };
        match <[u8; 32]>::try_from(key.as_slice()) {
            Ok(k) => lib.set_pack_key(Some(k)),
            Err(_) if key.is_empty() => lib.set_pack_key(None),
            Err(_) => {
                godot_error!("cuewerk: a pack key is 32 bytes");
                return false;
            }
        }
        true
    }

    /// Loads a project file (KDL, or a `.cwp` from `cuewerk pack`) and switches the buses and sounds to it.
    /// Returns "" or the error.
    #[func]
    fn load_project(&mut self, path: GString) -> GString {
        self.ensure();
        let (Some(lib), Some(ctl)) = (&self.lib, &mut self.ctl) else { return "cuewerk: not ready yet".into() };
        let path = ProjectSettings::singleton().globalize_path(&path).to_string();
        match engine::load_project(lib, std::path::Path::new(&path)) {
            Ok(p) => {
                if let Err(e) = ctl.set_project(&p) {
                    return GString::from(&e.to_string());
                }
                self.hot = Some(cuewerk::reload::HotReload::new(std::path::Path::new(&path), &p.def));
                self.project = Some(p);
                "".into()
            }
            Err(e) => GString::from(&e.to_string()),
        }
    }

    /// Starts a cue from the loaded project. Returns its player id, or -1.
    #[func]
    fn play(&mut self, cue: GString) -> i64 {
        let Some(c) = self.project.as_ref().and_then(|p| p.cue(&cue.to_string())).cloned() else {
            godot_error!("cuewerk: no cue \"{cue}\" in the loaded project");
            return -1;
        };
        match self.ctl.as_mut().map(|ctl| ctl.play(&c)) {
            Some(Ok(id)) => {
                self.cues.insert(id, c);
                id as i64
            }
            Some(Err(e)) => {
                godot_error!("cuewerk: {e}");
                -1
            }
            None => -1,
        }
    }

    #[func]
    fn stop(&mut self, player: i64) -> bool {
        self.call(|c| c.stop(player as u32))
    }
    #[func]
    fn set_state(&mut self, player: i64, state: GString) -> bool {
        self.call(|c| c.set_state(player as u32, &state.to_string()))
    }
    #[func]
    fn set_param(&mut self, player: i64, param: GString, value: f32) -> bool {
        self.call(|c| c.set_param(player as u32, &param.to_string(), value))
    }
    /// `timing`: "" (the section's exit), now, beat, bar, end or "every N".
    #[func]
    fn go(&mut self, player: i64, section: GString, timing: GString, fade_beats: f64) -> bool {
        let Some(at) = opt_timing(&timing) else { return false };
        self.call(|c| c.go(player as u32, &section.to_string(), at, fade_beats))
    }
    /// Moves to `section` at the first allowed boundary at or after `earliest_bar`; the bar arrives as `scheduled`.
    #[func]
    fn go_after(&mut self, player: i64, section: GString, earliest_bar: i64, timing: GString) -> bool {
        let Some(at) = opt_timing(&timing) else { return false };
        self.call(|c| c.go_after(player as u32, &section.to_string(), earliest_bar, at))
    }
    #[func]
    fn set_part(&mut self, player: i64, part: GString, on: bool, fade_beats: f64, timing: GString) -> bool {
        let Some(at) = timing_or(&timing, Timing::Now) else { return false };
        self.call(|c| c.set_part(player as u32, &part.to_string(), on, fade_beats, at))
    }
    /// Emits `due(player, token, time)` when the head of `bar` is heard.
    #[func]
    fn at_bar(&mut self, player: i64, bar: i64, token: i64) -> bool {
        self.call(|c| c.at_bar(player as u32, bar, token as u64))
    }
    #[func]
    fn duck(&mut self, player: i64, db: f32, hold_beats: f64, release_beats: f64, timing: GString) -> bool {
        let Some(at) = timing_or(&timing, Timing::Now) else { return false };
        self.call(|c| c.duck(player as u32, db, hold_beats, release_beats, at))
    }
    #[func]
    fn stinger(&mut self, player: i64, stinger: GString, timing: GString) -> bool {
        let Some(at) = timing_or(&timing, Timing::Now) else { return false };
        self.call(|c| c.stinger(player as u32, &stinger.to_string(), at))
    }
    /// Jumps to `secs` of song time along the default path (e.g. to skip the intro).
    #[func]
    fn seek(&mut self, player: i64, secs: f64) -> bool {
        self.call(|c| c.seek(player as u32, secs))
    }
    /// Plays a sound. Returns an id for `stop_sound`, or -1.
    #[func]
    pub fn play_sound(&mut self, sound: GString) -> i64 {
        let mut id = -1;
        self.call(|c| c.play_sound(&sound.to_string()).map(|i| id = i as i64));
        id
    }
    /// Plays a sound at `position`, panned and faded for the listener (see `set_listener`).
    #[func]
    pub fn play_sound_at(&mut self, sound: GString, position: Vector3) -> i64 {
        let mut id = -1;
        self.call(|c| c.play_sound_at(&sound.to_string(), position.to_array()).map(|i| id = i as i64));
        id
    }
    /// Moves a sound from `play_sound_at` (by the id it returned); nothing happens once it has ended.
    #[func]
    pub fn move_sound(&mut self, id: i64, position: Vector3) -> bool {
        self.call(|c| c.move_sound(id as u32, position.to_array()))
    }
    /// Where the listener is and which way is its right (e.g. the camera's `global_basis.x`).
    #[func]
    pub fn set_listener(&mut self, position: Vector3, right: Vector3) {
        self.listener = position;
        if let Some(c) = &mut self.ctl {
            let _ = c.set_listener(position.to_array(), right.to_array());
        }
    }
    #[func]
    fn set_project_param(&mut self, param: GString, value: f32) -> bool {
        self.call(|c| c.set_project_param(&param.to_string(), value))
    }
    #[func]
    fn set_bus_volume(&mut self, bus: GString, db: f32) -> bool {
        self.call(|c| c.set_bus_volume(&bus.to_string(), db))
    }
    /// Band levels (about 1.0 for a full-scale sine) of a bus with a `spectrum` effect.
    #[func]
    fn spectrum(&self, bus: GString, count: i64, low_hz: f32, high_hz: f32) -> PackedFloat32Array {
        match self.ctl.as_ref().map(|c| c.spectrum(&bus.to_string(), count.max(1) as usize, low_hz, high_hz)) {
            Some(Ok(v)) => PackedFloat32Array::from(v.as_slice()),
            Some(Err(e)) => {
                godot_error!("cuewerk: {e}");
                PackedFloat32Array::new()
            }
            None => PackedFloat32Array::new(),
        }
    }
    /// Seconds of audio the player hears now (output latency and offset taken off).
    #[func]
    fn heard_time(&mut self) -> f64 {
        self.ctl.as_mut().map_or(0.0, |c| c.clock.heard_time())
    }
    /// Song seconds of a player as heard now; -1 before its first event.
    #[func]
    fn song_time(&mut self, player: i64) -> f64 {
        self.ctl.as_mut().and_then(|c| c.clock.song_time_at(player as u32, std::time::Instant::now())).unwrap_or(-1.0)
    }
    /// The player's calibration offset in seconds; positive means notes come later.
    #[func]
    fn set_offset(&mut self, secs: f64) {
        if let Some(c) = &mut self.ctl {
            c.clock.offset = secs;
        }
    }
    /// Offset that cancels the median tap error against a click (taps in beats).
    #[func]
    fn calibration_offset(taps: PackedFloat64Array, click_bpm: f64) -> f64 {
        cuewerk::calibration_offset(taps.as_slice(), click_bpm)
    }
}

impl Cuewerk {
    /// Starts the engine and its output once; loads `project_file` (or the project setting) if set.
    fn ensure(&mut self) {
        if self.ctl.is_some() {
            return;
        }
        let device = if self.device {
            cuewerk::device::Device::default_output()
                .inspect_err(|e| godot_error!("cuewerk: {e}; using Godot's mixer"))
                .ok()
                .map(|mut d| {
                    d.set_buffer_frames(self.device_buffer.max(0) as u32);
                    d.set_exclusive(self.device_exclusive);
                    d
                })
        } else {
            None
        };
        let rate = device.as_ref().map_or(AudioServer::singleton().get_mix_rate() as u32, |d| d.rate());
        let (engine, ctl) = engine::new(rate);
        let lib = Arc::new(Library::new(rate));
        self._worker = Some(lib.spawn_worker());
        self.lib = Some(lib);
        self.ctl = Some(ctl);
        match device {
            Some(d) => match d.start(engine) {
                Ok(out) => self.device_output = Some(out),
                Err(e) => godot_error!("cuewerk: {e}"),
            },
            None => {
                let stream = Gd::from_init_fn(|base| CuewerkStream { engine: Mutex::new(Some(engine)), base });
                let mut player = AudioStreamPlayer::new_alloc();
                player.set_stream(&stream);
                player.set_bus(&self.output);
                // Starts when it enters the tree: this node may not be in it yet (see `instance`).
                player.set_autoplay(true);
                self.base_mut().add_child(&player);
            }
        }
        let path = match self.project_file.is_empty() {
            true => ProjectSettings::singleton().get_setting(PROJECT_SETTING).try_to::<GString>().unwrap_or_default(),
            false => self.project_file.clone(),
        };
        if !path.is_empty() {
            let e = self.load_project(path);
            if !e.is_empty() {
                godot_error!("{e}");
            }
        }
    }

    fn call(&mut self, f: impl FnOnce(&mut Controller) -> Result<(), engine::Error>) -> bool {
        match self.ctl.as_mut().map(f) {
            Some(Ok(())) => true,
            Some(Err(e)) => {
                godot_error!("cuewerk: {e}");
                false
            }
            None => false,
        }
    }

    /// The node in use, without making one (for stopping while the tree shuts down).
    pub fn existing() -> Option<Gd<Cuewerk>> {
        INSTANCE.with_borrow(|i| i.clone()).filter(|g| g.is_instance_valid())
    }

    /// Where the listener is (from `set_listener`).
    pub fn listener_position(&self) -> Vector3 {
        self.listener
    }

    fn emit(&mut self, e: Event, rate: f64) {
        if let EventKind::SoundEnded(id) = e.kind {
            self.base_mut().emit_signal("sound_ended", &[(id as i64).to_variant()]);
            return;
        }
        let p = e.player as i64;
        let t = e.frame as f64 / rate;
        let cue = self.cues.get(&e.player).cloned();
        // Events from before a reload may index sections the new cue lacks.
        let section_name = |s: usize| cue.as_ref().and_then(|c| c.def.sections.get(s)).map_or(GString::new(), |x| x.name.as_str().into());
        let (name, args): (&str, Vec<Variant>) = match e.kind {
            EventKind::Beat(b) => ("beat", vec![p.to_variant(), b.to_variant(), t.to_variant()]),
            EventKind::Bar(b) => ("bar", vec![p.to_variant(), b.to_variant(), t.to_variant()]),
            EventKind::Section(s) => ("section", vec![p.to_variant(), section_name(s).to_variant(), t.to_variant()]),
            EventKind::Marker { section, marker } => {
                let m = cue.as_ref().and_then(|c| c.def.sections.get(section)?.markers.get(marker)).map_or(GString::new(), |x| x.name.as_str().into());
                ("marker", vec![p.to_variant(), m.to_variant(), t.to_variant()])
            }
            EventKind::Scheduled { section, bar } => ("scheduled", vec![p.to_variant(), section_name(section).to_variant(), bar.to_variant()]),
            EventKind::Due(token) => ("due", vec![p.to_variant(), (token as i64).to_variant(), t.to_variant()]),
            EventKind::Ended => {
                self.cues.remove(&e.player);
                ("ended", vec![p.to_variant()])
            }
            EventKind::SoundEnded(_) => unreachable!(),
        };
        let player = match e.kind {
            EventKind::Ended => self.players.remove(&e.player),
            _ => self.players.get(&e.player).cloned(),
        };
        // Handlers may call back into this node: emit through `base_mut`, which allows that.
        let mut base = self.base_mut();
        base.emit_signal(name, &args);
        if let Some(mut pl) = player {
            CuewerkPlayer::deliver(&mut pl, name, &args[1..], e.kind);
        }
    }
}

fn opt_timing(s: &GString) -> Option<Option<Timing>> {
    let s = s.to_string();
    if s.is_empty() {
        return Some(None);
    }
    match Timing::parse(&s) {
        Some(t) => Some(Some(t)),
        None => {
            godot_error!("cuewerk: bad timing \"{s}\" (now, beat, bar, end or \"every N\")");
            None
        }
    }
}

fn timing_or(s: &GString, default: Timing) -> Option<Timing> {
    opt_timing(s).map(|t| t.unwrap_or(default))
}
