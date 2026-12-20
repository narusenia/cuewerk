# 8. Godot

The Godot binding is a GDExtension with the `Cuewerk` node, and the scene nodes of [Scene objects](12-scene-objects.md). It is tested with Godot 4.8.

## Setup

1. Build the extension: `cargo build -p cuewerk-godot --release`.
2. Copy [godot/demo/cuewerk.gdextension](../../godot/demo/cuewerk.gdextension) and the [godot/demo/icons](../../godot/demo/icons) folder into your project, and point the library paths at the built library. The editor shows node icons only from files inside the project, so keep the `[icons]` paths under `res://`.
3. Add a `Cuewerk` node (from code or the scene tree), wait one frame for it to be ready, and load a project. Or set the project setting `cuewerk/project` and use `Cuewerk.instance()` or the [scene nodes](12-scene-objects.md), which make the node when needed.

```gdscript
@onready var cw: Cuewerk = $Cuewerk

func _ready():
    await get_tree().process_frame
    var err = cw.load_project("res://audio/project.kdl")
    if err != "":
        push_error(err)
        return
    var id = cw.play("battle")
    cw.beat.connect(_on_beat)
    cw.set_state(id, "calm")

func _on_beat(player: int, beat: int, time: float):
    print("beat ", beat, " heard at ", time)
```

Use [name constants](10-cli.md#check) instead of string literals: `cw.play(Names.Battle.NAME)`.

## Properties

Read when the node becomes ready; change them before adding it to the tree.

| Property | Default | Meaning |
|---|---|---|
| `project_file` | "" | A project to load when ready; empty uses the project setting `cuewerk/project`. |
| `output` | `"Master"` | The Godot bus the mix goes to, when playing through Godot. |
| `device` | false | Play straight to the OS default output device instead of through Godot's mixer: lower latency and a steadier clock. |
| `device_buffer` | 0 | Frames per device callback with `device`; 0 keeps the OS default. 128 or 256 is a good start. |
| `device_exclusive` | false | With `device` on Windows, take the device alone (WASAPI exclusive mode): about 6 ms instead of about 31 ms, while other applications are silenced. Falls back to shared mode when refused. Best offered to players as a setting. |
| `hot_reload` | on in debug builds | Reload the project when its files are saved ([hot reload](11-shipping.md#hot-reload)). |

## Methods

Methods that take a player use the id from `play`. Methods returning `bool` return false and print the reason as an error on failure (an unknown name, for instance).

### Project

| Method | Returns | Does |
|---|---|---|
| `load_project(path)` | String | Loads a KDL or `.cwp` and switches buses and sounds to it. Returns "" or the error. cuewerk reads plain files: `res://` paths work in the editor, but files packed into an exported `.pck` cannot be read, so ship them next to the game. |
| `set_pack_key(key: PackedByteArray)` | bool | The key for packs encrypted with a key: 32 bytes, or empty to clear. Call before `load_project`. |
| `Cuewerk.instance()` | Cuewerk | Static. The node in use, made and added to the scene root if there is none. |

### Players

| Method | Returns | Does |
|---|---|---|
| `play(cue)` | int | Starts a cue or ambience. Returns the player id, or -1. |
| `play_cue(cue)` | CuewerkPlayer | Starts a cue or ambience and returns a [player object](12-scene-objects.md#player-objects), or null. |
| `stop(player)` | bool | Stops at once. |
| `set_state(player, state)` | bool | Switches to a [state](03-music.md#states). |
| `set_param(player, param, value)` | bool | Sets a cue or ambience [parameter](03-music.md#parameters). |
| `go(player, section, timing, fade_beats)` | bool | Moves to a section; timing "" uses the section's `exit=`. |
| `go_after(player, section, earliest_bar, timing)` | bool | Moves at the first allowed boundary at or after a bar. |
| `set_part(player, part, on, fade_beats, timing)` | bool | Fades a part in or out; timing "" means now. |
| `stinger(player, stinger, timing)` | bool | Plays a stinger; timing "" means now. |
| `duck(player, db, hold_beats, release_beats, timing)` | bool | Ducks the cue; timing "" means now. |
| `at_bar(player, bar, token)` | bool | Emits `due` with `token` at the head of the bar. |
| `seek(player, secs)` | bool | Jumps to a song time along the default path. |

Timings are the strings `"now"`, `"beat"`, `"bar"`, `"end"` or `"every 4"` ([timings](01-concepts.md#timings)).

### Sounds and mix

| Method | Returns | Does |
|---|---|---|
| `play_sound(sound)` | int | Plays a [sound](04-sounds.md). Returns an id for `stop_sound`, or -1. |
| `stop_sound(id, fade_secs = 0.05)` | bool | Stops a playing sound, fading out. |
| `play_sound_at(sound, position: Vector3)` | int | Plays a sound at a position. Returns an id for `move_sound` and `stop_sound`, or -1. |
| `move_sound(id, position: Vector3)` | bool | Moves a playing positioned sound. |
| `set_listener(position: Vector3, right: Vector3)` | | Where the listener is and which way is its right. |
| `set_project_param(param, value)` | bool | Sets a [project parameter](02-project-file.md#project-parameters). |
| `set_bus_volume(bus, db)` | bool | A bus volume in dB, on top of its `volume=`. |
| `spectrum(bus, count, low_hz, high_hz)` | PackedFloat32Array | Band levels of a bus with a `spectrum` effect; empty on error. |

### Clock

| Method | Returns | Does |
|---|---|---|
| `heard_time()` | float | Seconds of audio heard now. |
| `song_time(player)` | float | Song seconds of a player as heard now; -1 before its first event. |
| `set_offset(secs)` | | The player's calibration offset. |
| `Cuewerk.calibration_offset(taps, click_bpm)` | float | Static. The offset that cancels the median tap error. |

See [Clock and events](07-clock-and-events.md).

## Signals

| Signal | Arguments |
|---|---|
| `beat` | player: int, beat: int, time: float |
| `bar` | player: int, bar: int, time: float |
| `section` | player: int, section: String, time: float |
| `marker` | player: int, marker: String, time: float |
| `scheduled` | player: int, section: String, bar: int |
| `due` | player: int, token: int, time: float |
| `ended` | player: int |
| `reloaded` | error: String ("" when it worked) |
| `sound_ended` | id: int |

## Testing

`mise run godot-test` runs a headless check of the binding in [godot/demo](../../godot/demo).
