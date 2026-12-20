# 2. Project files

A project is one [KDL](https://kdl.dev) file. It holds everything the game loads at once: buses, project parameters, sound effects, cues and ambiences.

```kdl
cuewerk 1

bus "Music" volume=-4 { compressor sidechain="SFX"; lowpass }
bus "SFX"

param "underwater" default=0 { lowpass "Music" 0 20000 1 600 }

sound "click" "ui/click.wav" bus="SFX"

cue "battle" bpm=128 bus="Music" {
    section "loop" next="loop" { part "all" "music/battle.wav" }
}

ambience "forest" { bed "wind" "amb/wind.wav" }
```

## The header

The first node must be `cuewerk 1`: the format version. A file with a newer version than the running cuewerk is refused rather than misread.

## Top-level nodes

| Node | Chapter |
|---|---|
| `bus` | [Buses and effects](06-buses-and-effects.md) |
| `param` | Project parameters, below |
| `sound` | [Sound effects](04-sounds.md) |
| `cue` | [Music](03-music.md) |
| `ambience` | [Ambience](05-ambience.md) |

Names (of cues, sections, parts, states, sounds, buses...) are any text and are case-sensitive. A name can be used once per kind in its scope: two sections of one cue cannot share a name, but two cues can each have a section `"loop"`. Nodes can come in any order.

## Paths

File paths are relative to the KDL file. Use `/` on every platform.

```kdl
part "drums" "music/battle/drums.wav"
```

## Project parameters

A project parameter is a number the game sets for the whole mix (`set_project_param`), such as "underwater" or "pause menu open". Its children map it onto buses through [curves](03-music.md#curves):

```kdl
param "underwater" default=0 {
    lowpass "Music" 0 20000 1 600              // the bus's first lowpass: cutoff in Hz
    volume "SFX" 0 0 1 -8                      // dB added to the bus volume
    effect "SFX" "delay" "wet" 0 0 1 0.4       // any movable value of the bus's first effect of that kind
}
```

| Target | Arguments | Moves |
|---|---|---|
| `volume` | bus, curve | the bus's volume, in dB on top of `volume=` |
| `lowpass` | bus, curve | the cutoff (Hz) of the bus's first `lowpass` |
| `effect` | bus, effect kind, value name, curve | that value of the bus's first effect of that kind; the values per effect are listed in [Buses and effects](06-buses-and-effects.md#effects) |

`default=` is the value before the game sets one (default 0). Several parameters may move the same bus volume: their dB add up. For effect values, the last one applied wins.

Cues have their own parameters as well, set per player ([Music](03-music.md#parameters)).

## Unknown names are errors

A misspelled property or node is an error, not something silently ignored. The one exception is `cue`: properties it does not know (`title="Battle"`, `composer="..."`) are kept as metadata for the game.

## Errors

Loading reports the file, the line and what is wrong, for example:

```text
battle.kdl:12: unknown part "drum"
battle.kdl:4: section "intro": 7.512 s is not a whole number of bars at 128 BPM
```

The game gets this message from `load_project` (Godot returns it; Unity logs it). `cuewerk check` reports the same without starting a game ([Command line](10-cli.md#check)).

## Name constants

`cuewerk check --gdscript` and `--csharp` write every name in the project as constants, so game code that uses a removed or renamed name stops compiling instead of failing while playing. See [Command line](10-cli.md#check).
