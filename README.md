# cuewerk

Interactive music middleware for games, written in Rust.

cuewerk owns the mix and the clock. It plays music and sound effects with sample-accurate transitions, and drives sections, layers, parameters and ambience from plain-text data, so the same song behaves and sounds the same in Godot and Unity.

- **Sample-accurate music**: sections, layers and stingers switch on exact beats and bars; the game reads a smooth, latency-compensated song position and timestamped beat events.
- **Same data, every engine**: one KDL description drives Godot (GDExtension) and Unity (C#), through cuewerk's own buses and effects.
- **No build step in development**: the runtime reads KDL and WAV/FLAC directly and reloads them while the game runs.
- **Living ambience**: looping beds, randomized one-shots and state- or parameter-driven crossfades, optionally on the music's beat.

Status: v0.2, the Rust core with buses and effects, offline rendering, and a Godot extension. Unity comes in v0.6. See [docs/requirements/overview.md](docs/requirements/overview.md) and [docs/implementation/roadmap.md](docs/implementation/roadmap.md).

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
cargo test
```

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

`mise run godot-test` runs a headless check of the binding in [godot/demo](godot/demo).

The full format is described at the top of [src/data.rs](src/data.rs), and the operations file at the top of [src/offline.rs](src/offline.rs).

Platforms: macOS, Windows, Linux; Android and iOS through Unity.
