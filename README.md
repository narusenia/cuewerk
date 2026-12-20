# cuewerk

Interactive music middleware for games, written in Rust.

cuewerk owns the mix and the clock. It plays music and sound effects with sample-accurate transitions, and drives sections, layers, parameters and ambience from plain-text data, so the same song behaves and sounds the same in Godot and Unity.

- **Sample-accurate music**: sections, layers and stingers switch on exact beats and bars; the game reads a smooth, latency-compensated song position and timestamped beat events.
- **Same data, every engine**: one KDL description drives Godot (GDExtension) and Unity (C#), through cuewerk's own buses and effects.
- **No build step in development**: the runtime reads KDL and WAV/FLAC directly and reloads them while the game runs.
- **Living ambience**: looping beds, randomized one-shots and state- or parameter-driven crossfades, optionally on the music's beat.
- **Scene objects**: cue, speaker, listener and zone nodes for Godot and components for Unity, with name pickers in the editor.

Status: v0.5. The Rust core with buses and effects, offline rendering, device output (WASAPI exclusive mode on Windows), hot reload, name checks, ambience, release packs, a Godot extension and a Unity package. See [docs/requirements/overview.md](docs/requirements/overview.md) and [docs/implementation/roadmap.md](docs/implementation/roadmap.md).

**Documentation: [the cuewerk reference](docs/reference/README.md)** covers the data format, the Godot and Unity APIs, the command line and shipping.

## Try it

```kdl
cuewerk 1
cue "battle" bpm=128 meter=4 {
    section "intro" next="loop" { part "all" "intro.wav" }
    section "loop" next="loop" exit="every 4" {
        part "drums" "loop_drums.wav" gain=-6
        part "bass" "loop_bass.wav"
    }
    section "outro" { part "all" "outro.wav" }
    state "calm" parts="drums" fade=1
    state "won" section="outro"
    param "far" default=0 { lowpass 0 20000 1 400 }
}
```

```sh
# ops.txt: "<time> <op>" per line, e.g. "bar:8 state calm", "30 state won"
cargo run --release -- render battle.kdl --ops ops.txt -o out.wav
# Play through the device; type an op such as "state calm" and Enter. --tap plays a sound on an empty line.
cargo run --release -- play battle.kdl --buffer 128 --tap hit
# How closely the heard-time clock follows real time, and the reported output latency.
cargo run --release -- latency --buffer 128
# On Windows, --exclusive takes the device alone (WASAPI exclusive mode): about 6 ms instead of about 31 ms.
# play reloads the project when the KDL or a sound file is saved, keeping the cue where it is.
# Release file: the KDL and its sounds in one .cwp, Vorbis by default (--codec flac), optionally encrypted.
cargo run --release -- pack battle.kdl -o music.cwp --encrypt light
# Every name resolved and every file opened; also writes name constants for game code.
cargo run --release -- check battle.kdl --gdscript names.gd --csharp Names.cs
cargo test
```

Godot (`device`, `device_buffer`, `device_exclusive`) and Unity (`output`, `bufferFrames`, `exclusiveMode`) can play straight to the device instead of through the engine's mixer. Unity does so by default on Windows and Android (ADR-0013, ADR-0015).

Hot reload: saving the KDL or a sound file switches playing cues to the new content in place; a broken save keeps the old content and reports why. Godot `hot_reload` (signal `reloaded`) and Unity `hotReload` are on in debug builds.

### Godot

Build the extension with `cargo build -p cuewerk-godot` and copy [godot/demo/cuewerk.gdextension](godot/demo/cuewerk.gdextension) into your project, pointing its paths at the built library. Then:

```gdscript
var cw = Cuewerk.new()
add_child(cw)
await get_tree().process_frame
cw.load_project("res://music/battle.kdl")
var id = cw.play("battle")
cw.beat.connect(func(_player, beat, _time): print(beat))
cw.set_state(id, "calm")
```

Or skip the code: set the project setting `cuewerk/project` and add `CuewerkCue`, `CuewerkSpeaker3D` and `CuewerkListener3D` nodes ([scene objects](docs/reference/12-scene-objects.md)).

`mise run godot-test` runs a headless check of the binding in [godot/demo](godot/demo).

### Unity

Add a release to `Packages/manifest.json`; it carries the native libraries for every platform:

```json
"com.cuewerk.cuewerk": "https://github.com/narusenia/cuewerk.git#upm/v0.7.1"
```

Or skip the code: put `CuewerkCue`, `CuewerkSpeaker` and `CuewerkListener` components in the scene and name the project in a `CuewerkAudio`'s `projectFile` ([scene objects](docs/reference/12-scene-objects.md)).

To work on the package itself, build the macOS library with `mise run unity-plugin` and use `"file:/path/to/cuewerk/unity"`.
In a release build, load a `.cwp` from `cuewerk pack` instead of the KDL (`SetPackKey` first if it was packed with a key).

Put a `CuewerkAudio` component on a GameObject with an AudioSource:

```csharp
var cw = GetComponent<Cuewerk.CuewerkAudio>();
cw.LoadProject(Path.Combine(Application.streamingAssetsPath, "music/battle.kdl"));
int id = cw.Play("battle");
cw.OnBeat += (player, beat, time) => Debug.Log(beat);
cw.SetState(id, "calm");
```

The full format, every API and the operations file are in [the reference](docs/reference/README.md).

Platforms: macOS, Windows, Linux; Android and iOS through Unity.

## License

MIT OR Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
