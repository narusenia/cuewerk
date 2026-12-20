//! Scene objects over the `Cuewerk` node: a player object per cue (signals and calls without ids, awaitable
//! bars), and nodes that play from the scene tree: `CuewerkCue`, `CuewerkSpeaker3D`, `CuewerkListener3D` and
//! `CuewerkZone3D`. They find the node with `Cuewerk.instance()`. In the editor, their name properties list the
//! names in the project setting `cuewerk/project`.

use std::cell::RefCell;
use std::collections::HashMap;

use cuewerk::engine::EventKind;
use godot::classes::{Engine, INode, INode3D, Node3D, ProjectSettings};
use godot::prelude::*;
use godot::register::info::{PropertyHint, PropertyHintInfo, PropertyInfo};

use crate::{Cuewerk, PROJECT_SETTING};

fn in_editor() -> bool {
    Engine::singleton().is_editor_hint()
}

thread_local! {
    /// The project setting's file, its modification time and its name listing.
    static NAMES: RefCell<(String, Option<std::time::SystemTime>, String)> = const { RefCell::new((String::new(), None, String::new())) };
}

/// Names of `kinds` in `scope` ("" for project-level names) from the project setting's KDL file, for pickers.
fn names(kinds: &[&str], scope: &str) -> Vec<String> {
    let setting = ProjectSettings::singleton().get_setting(PROJECT_SETTING).try_to::<GString>().unwrap_or_default();
    if setting.is_empty() {
        return vec![];
    }
    let path = ProjectSettings::singleton().globalize_path(&setting).to_string();
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    NAMES.with_borrow_mut(|cache| {
        if cache.0 != path || cache.1 != modified {
            // A pack cannot be listed (it may be encrypted); pickers then take free text.
            let listing = cuewerk::data::read_file(std::path::Path::new(&path)).map(|p| cuewerk::names::listing(&p)).unwrap_or_default();
            *cache = (path, modified, listing);
        }
        cache.2
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                let (k, s, n) = (f.next()?, f.next()?, f.next()?);
                (kinds.contains(&k) && s == scope).then(|| n.to_string())
            })
            .collect()
    })
}

/// Turns a string property into a picker of `list` (free text still allowed).
fn pick(property: &mut PropertyInfo, list: Vec<String>) {
    if !list.is_empty() {
        property.hint_info = PropertyHintInfo { hint: PropertyHint::ENUM_SUGGESTION, hint_string: GString::from(&list.join(",")) };
    }
}

/// Resolves when something happens (from `CuewerkPlayer.wait_bar`): `await player.wait_bar(16)`.
#[derive(GodotClass)]
#[class(init, base = RefCounted)]
pub struct CuewerkWait {
    base: Base<RefCounted>,
}

#[godot_api]
impl CuewerkWait {
    #[signal]
    fn done();
}

/// Tokens at or above this are `wait_bar`'s own; `at_bar` tokens stay below it.
const WAIT_TOKENS: u64 = 1 << 62;

/// One playing cue or ambience, from `Cuewerk.play_cue` or a `CuewerkCue`. Its signals carry no player id.
#[derive(GodotClass)]
#[class(no_init, base = RefCounted)]
pub struct CuewerkPlayer {
    id: u32,
    cw: Gd<Cuewerk>,
    /// A node that gets the same signals (its `CuewerkCue`).
    node: Option<Gd<Node>>,
    waits: HashMap<u64, Gd<CuewerkWait>>,
    next_wait: u64,
    ended: bool,
    base: Base<RefCounted>,
}

impl CuewerkPlayer {
    pub fn new(id: u32, cw: Gd<Cuewerk>) -> Gd<Self> {
        Gd::from_init_fn(|base| CuewerkPlayer { id, cw, node: None, waits: HashMap::new(), next_wait: 0, ended: false, base })
    }

    /// Passes an event on as a signal (args without the player id), or resolves a `wait_bar`.
    pub fn deliver(this: &mut Gd<Self>, name: &str, args: &[Variant], kind: EventKind) {
        let (node, fired) = {
            let mut p = this.bind_mut();
            let fired: Vec<Gd<CuewerkWait>> = match kind {
                EventKind::Due(t) if t >= WAIT_TOKENS => p.waits.remove(&t).into_iter().collect(),
                EventKind::Ended => {
                    p.ended = true;
                    // Nothing more will come: let every await go on.
                    p.waits.drain().map(|(_, w)| w).collect()
                }
                _ => vec![],
            };
            (p.node.clone().filter(|n| n.is_instance_valid()), fired)
        };
        for mut w in fired {
            w.emit_signal("done", &[]);
        }
        if matches!(kind, EventKind::Due(t) if t >= WAIT_TOKENS) {
            return;
        }
        this.emit_signal(name, args);
        // A handler of the signal above may have freed the node.
        if let Some(mut n) = node.filter(|n| n.is_instance_valid()) {
            n.emit_signal(name, args);
        }
    }

    /// Runs `f` on the `Cuewerk` node, or gives `R::default()` once it is gone (the tree shutting down).
    fn with<R: Default>(&self, f: impl FnOnce(&mut Cuewerk) -> R) -> R {
        let mut cw = self.cw.clone();
        if !cw.is_instance_valid() {
            return R::default();
        }
        f(&mut cw.bind_mut())
    }
}

#[godot_api]
impl CuewerkPlayer {
    #[signal]
    fn beat(beat: i64, time: f64);
    #[signal]
    fn bar(bar: i64, time: f64);
    #[signal]
    fn section(section: GString, time: f64);
    #[signal]
    fn marker(marker: GString, time: f64);
    #[signal]
    fn scheduled(section: GString, bar: i64);
    #[signal]
    fn due(token: i64, time: f64);
    #[signal]
    fn ended();

    /// The player id, for the `Cuewerk` node's own methods.
    #[func]
    fn get_id(&self) -> i64 {
        self.id as i64
    }
    #[func]
    fn is_playing(&self) -> bool {
        !self.ended
    }
    #[func]
    fn set_state(&self, state: GString) -> bool {
        self.with(|c| c.set_state(self.id as i64, state))
    }
    #[func]
    fn set_param(&self, param: GString, value: f32) -> bool {
        self.with(|c| c.set_param(self.id as i64, param, value))
    }
    #[func]
    fn go(&self, section: GString, #[opt(default = "")] timing: GString, #[opt(default = 0.0)] fade_beats: f64) -> bool {
        self.with(|c| c.go(self.id as i64, section, timing, fade_beats))
    }
    #[func]
    fn go_after(&self, section: GString, earliest_bar: i64, #[opt(default = "")] timing: GString) -> bool {
        self.with(|c| c.go_after(self.id as i64, section, earliest_bar, timing))
    }
    #[func]
    fn set_part(&self, part: GString, on: bool, #[opt(default = 0.0)] fade_beats: f64, #[opt(default = "")] timing: GString) -> bool {
        self.with(|c| c.set_part(self.id as i64, part, on, fade_beats, timing))
    }
    #[func]
    fn stinger(&self, stinger: GString, #[opt(default = "")] timing: GString) -> bool {
        self.with(|c| c.stinger(self.id as i64, stinger, timing))
    }
    #[func]
    fn duck(&self, db: f32, hold_beats: f64, release_beats: f64, #[opt(default = "")] timing: GString) -> bool {
        self.with(|c| c.duck(self.id as i64, db, hold_beats, release_beats, timing))
    }
    #[func]
    fn at_bar(&self, bar: i64, token: i64) -> bool {
        if token as u64 >= WAIT_TOKENS {
            godot_error!("cuewerk: at_bar tokens must be below 2^62");
            return false;
        }
        self.with(|c| c.at_bar(self.id as i64, bar, token))
    }
    #[func]
    fn seek(&self, secs: f64) -> bool {
        self.with(|c| c.seek(self.id as i64, secs))
    }
    #[func]
    fn stop(&self) -> bool {
        self.with(|c| c.stop(self.id as i64))
    }
    /// Song seconds as heard now; -1 before the first event.
    #[func]
    fn song_time(&self) -> f64 {
        if !self.cw.is_instance_valid() {
            return -1.0;
        }
        self.with(|c| c.song_time(self.id as i64))
    }
    /// A signal for `await` that fires when the head of `bar` is heard (at once if it has passed, or when the
    /// player ends): `await player.wait_bar(16)`.
    #[func]
    fn wait_bar(&mut self, bar: i64) -> Signal {
        let w = CuewerkWait::new_gd();
        let signal = Signal::from_object_signal(&w, "done");
        if self.ended {
            w.clone().call_deferred("emit_signal", &["done".to_variant()]);
            return signal;
        }
        let token = WAIT_TOKENS + self.next_wait;
        self.next_wait += 1;
        self.waits.insert(token, w);
        if !self.with(|c| c.at_bar(self.id as i64, bar, token as i64))
            && let Some(w) = self.waits.remove(&token)
        {
            w.clone().call_deferred("emit_signal", &["done".to_variant()]);
        }
        signal
    }
}

/// Plays a cue or ambience from the scene: set `cue`, and it plays while the node is in the tree.
#[derive(GodotClass)]
#[class(tool, base = Node)]
pub struct CuewerkCue {
    /// The cue or ambience to play.
    #[export]
    cue: GString,
    /// Play when the node enters the tree.
    #[export]
    autoplay: bool,
    /// State to switch to when it starts; empty for none.
    #[export]
    start_state: GString,
    player: Option<Gd<CuewerkPlayer>>,
    base: Base<Node>,
}

#[godot_api]
impl INode for CuewerkCue {
    fn init(base: Base<Node>) -> Self {
        CuewerkCue { cue: GString::new(), autoplay: true, start_state: GString::new(), player: None, base }
    }
    fn ready(&mut self) {
        if !in_editor() && self.autoplay {
            self.play();
        }
    }
    fn exit_tree(&mut self) {
        if !in_editor() {
            self.stop();
        }
    }
    fn on_validate_property(&self, property: &mut PropertyInfo) {
        match property.property_name.to_string().as_str() {
            "cue" => pick(property, names(&["cue", "ambience"], "")),
            "start_state" => pick(property, names(&["state"], &self.cue.to_string())),
            _ => {}
        }
    }
}

#[godot_api]
impl CuewerkCue {
    #[signal]
    fn beat(beat: i64, time: f64);
    #[signal]
    fn bar(bar: i64, time: f64);
    #[signal]
    fn section(section: GString, time: f64);
    #[signal]
    fn marker(marker: GString, time: f64);
    #[signal]
    fn scheduled(section: GString, bar: i64);
    #[signal]
    fn due(token: i64, time: f64);
    #[signal]
    fn ended();

    /// Starts the cue (again, if it was playing). Returns false if it could not.
    #[func]
    fn play(&mut self) -> bool {
        self.stop();
        let Some(mut p) = Cuewerk::instance().bind_mut().play_cue(self.cue.clone()) else { return false };
        p.bind_mut().node = Some(self.to_gd().upcast());
        if !self.start_state.is_empty() {
            p.bind().set_state(self.start_state.clone());
        }
        self.player = Some(p);
        true
    }
    #[func]
    fn stop(&mut self) {
        if let Some(mut p) = self.player.take() {
            // Its `ended` (and anything else still queued) is no longer this node's.
            p.bind_mut().node = None;
            if p.bind().is_playing() {
                p.bind().stop();
            }
        }
    }
    /// The playing player, for every other call (`go`, `stinger`, `wait_bar`...); null when stopped.
    #[func]
    fn get_player(&self) -> Option<Gd<CuewerkPlayer>> {
        self.player.clone().filter(|p| p.bind().is_playing())
    }
    #[func]
    fn set_state(&self, state: GString) -> bool {
        self.get_player().is_some_and(|p| p.bind().set_state(state))
    }
    #[func]
    fn set_param(&self, param: GString, value: f32) -> bool {
        self.get_player().is_some_and(|p| p.bind().set_param(param, value))
    }
}

/// Plays a project sound at this node's position, following it as it moves.
#[derive(GodotClass)]
#[class(tool, base = Node3D)]
pub struct CuewerkSpeaker3D {
    /// The project sound (with `loop=#true` for a sound that keeps going).
    #[export]
    sound: GString,
    /// Play when the node enters the tree.
    #[export]
    autoplay: bool,
    /// Seconds to fade out over when stopped or removed.
    #[export]
    fade_out: f64,
    playing: Vec<i64>,
    at: Vector3,
    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for CuewerkSpeaker3D {
    fn init(base: Base<Node3D>) -> Self {
        CuewerkSpeaker3D { sound: GString::new(), autoplay: false, fade_out: 0.05, playing: vec![], at: Vector3::ZERO, base }
    }
    fn ready(&mut self) {
        if in_editor() {
            return;
        }
        if self.autoplay {
            self.play();
        }
    }
    fn process(&mut self, _delta: f64) {
        let at = self.base().get_global_position();
        if in_editor() || self.playing.is_empty() || at == self.at {
            return;
        }
        self.at = at;
        let mut cw = Cuewerk::instance();
        let mut cw = cw.bind_mut();
        for &id in &self.playing {
            cw.move_sound(id, at);
        }
    }
    fn exit_tree(&mut self) {
        if !in_editor() {
            self.stop();
        }
    }
    fn on_validate_property(&self, property: &mut PropertyInfo) {
        if property.property_name == "sound" {
            pick(property, names(&["sound"], ""));
        }
    }
}

#[godot_api]
impl CuewerkSpeaker3D {
    /// Every sound this speaker played has ended.
    #[signal]
    fn finished();

    /// Plays the sound here (on top of any still playing). Returns its id, or -1.
    #[func]
    fn play(&mut self) -> i64 {
        self.at = self.base().get_global_position();
        let mut cw = Cuewerk::instance();
        let ended = Callable::from_object_method(&self.to_gd(), "on_sound_ended");
        if !cw.is_connected("sound_ended", &ended) {
            cw.connect("sound_ended", &ended);
        }
        let id = cw.bind_mut().play_sound_at(self.sound.clone(), self.at);
        if id >= 0 {
            self.playing.push(id);
        }
        id
    }
    /// Stops every sound this speaker is playing, fading over `fade_out`; `finished` follows.
    #[func]
    fn stop(&mut self) {
        let Some(mut cw) = Cuewerk::existing() else { return };
        for &id in &self.playing {
            cw.bind_mut().stop_sound(id, self.fade_out);
        }
    }
    #[func]
    fn is_playing(&self) -> bool {
        !self.playing.is_empty()
    }
    #[func]
    fn on_sound_ended(&mut self, id: i64) {
        let before = self.playing.len();
        self.playing.retain(|&p| p != id);
        if before > 0 && self.playing.is_empty() {
            self.base_mut().emit_signal("finished", &[]);
        }
    }
}

/// Hears for positioned sounds: put it on the camera (or the player). Its right is its local +X.
#[derive(GodotClass)]
#[class(init, base = Node3D)]
pub struct CuewerkListener3D {
    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for CuewerkListener3D {
    fn process(&mut self, _delta: f64) {
        let t = self.base().get_global_transform();
        Cuewerk::instance().bind_mut().set_listener(t.origin, t.basis.col_a());
    }
}

/// A sphere that drives a `CuewerkCue` by how close the listener is: a parameter goes from 1 within `radius` to
/// 0 at `radius + blend`, and states switch when the listener crosses `radius`.
#[derive(GodotClass)]
#[class(tool, base = Node3D)]
pub struct CuewerkZone3D {
    /// The `CuewerkCue` to drive.
    #[export]
    target: NodePath,
    /// The cue's parameter to set from 0 (far) to 1 (inside); empty for none.
    #[export]
    param: GString,
    #[export]
    radius: f32,
    /// Distance outside `radius` over which the parameter falls to 0.
    #[export]
    blend: f32,
    /// State when the listener comes inside `radius`; empty for none.
    #[export]
    enter_state: GString,
    /// State when it leaves; empty for none.
    #[export]
    exit_state: GString,
    inside: bool,
    value: f32,
    drawn: (f32, f32),
    /// The player id the value and state were last sent to.
    applied: u32,
    base: Base<Node3D>,
}

impl CuewerkZone3D {
    /// (radius, blend), for the editor's gizmo.
    pub fn extent(&self) -> (f32, f32) {
        (self.radius, self.blend)
    }
}

#[godot_api]
impl INode3D for CuewerkZone3D {
    fn init(base: Base<Node3D>) -> Self {
        CuewerkZone3D {
            target: NodePath::default(),
            param: GString::new(),
            radius: 5.0,
            blend: 5.0,
            enter_state: GString::new(),
            exit_state: GString::new(),
            inside: false,
            value: -1.0,
            drawn: (5.0, 5.0),
            applied: 0,
            base,
        }
    }
    fn process(&mut self, _delta: f64) {
        if in_editor() {
            // The 3D view draws the radius: redraw when it is edited.
            if (self.radius, self.blend) != self.drawn {
                self.drawn = (self.radius, self.blend);
                self.base_mut().update_gizmos();
            }
            return;
        }
        let Some(cue) = self.cue() else { return };
        let Some(player) = cue.bind().get_player() else { return };
        let d = self.base().get_global_position().distance_to(Cuewerk::instance().bind().listener_position());
        let value = zone_value(d, self.radius, self.blend);
        let id = player.bind().id;
        if id != self.applied {
            // A new (or restarted) cue: send the current value and state again.
            self.applied = id;
            self.value = -1.0;
            self.inside = d > self.radius;
        }
        if !self.param.is_empty() && (value - self.value).abs() > 1e-4 {
            self.value = value;
            cue.bind().set_param(self.param.clone(), value);
        }
        let inside = d <= self.radius;
        if inside != self.inside {
            self.inside = inside;
            let state = if inside { &self.enter_state } else { &self.exit_state };
            if !state.is_empty() {
                cue.bind().set_state(state.clone());
            }
        }
    }
    fn on_validate_property(&self, property: &mut PropertyInfo) {
        let scope = || self.cue().map(|c| c.bind().cue.to_string()).unwrap_or_default();
        match property.property_name.to_string().as_str() {
            "param" => pick(property, names(&["param"], &scope())),
            "enter_state" | "exit_state" => pick(property, names(&["state"], &scope())),
            _ => {}
        }
    }
}

impl CuewerkZone3D {
    fn cue(&self) -> Option<Gd<CuewerkCue>> {
        if self.target.is_empty() {
            return None;
        }
        self.base().get_node_or_null(&self.target).and_then(|n| n.try_cast::<CuewerkCue>().ok())
    }
}

/// 1 within `radius`, falling in a straight line to 0 at `radius + blend`.
fn zone_value(distance: f32, radius: f32, blend: f32) -> f32 {
    if blend <= 0.0 {
        return if distance <= radius { 1.0 } else { 0.0 };
    }
    (1.0 - (distance - radius) / blend).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn zone_value_falls_off_outside_the_radius() {
        assert_eq!([3.0, 5.0, 7.5, 10.0, 20.0].map(|d| super::zone_value(d, 5.0, 5.0)), [1.0, 1.0, 0.5, 0.0, 0.0]);
        assert_eq!([5.0, 5.1].map(|d| super::zone_value(d, 5.0, 0.0)), [1.0, 0.0]);
    }
}
