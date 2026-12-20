# 6. Buses and effects

Every cue, ambience, stinger and sound plays on a bus. A bus runs its effects in the order written, applies its volume, and sends the result on to another bus or to `Master`, which goes to the output.

```kdl
bus "Music" volume=-4 {
    compressor sidechain="SFX" threshold=-24 ratio=4
    lowpass
    spectrum
}
bus "Room" send="SFX" { reverb room=0.6 wet=0.3 }
bus "SFX" { highpass cutoff=80 }
bus "Master" { limiter }
```

## `bus`

| Property | Default | Meaning |
|---|---|---|
| `volume=` | 0 | Volume in dB, applied after the effects. |
| `send=` | `"Master"` | The bus this one feeds into. |

`Master` always exists; write `bus "Master"` only to give it effects or a volume. Sends and sidechains must not form a loop; cuewerk mixes each bus after every bus it hears.

The game changes a bus's volume with `set_bus_volume(bus, db)` (on top of `volume=`), or through a [project parameter](02-project-file.md#project-parameters).

## Effects

Effects are children of a bus, run top to bottom. A bus may have several effects of one kind (for EQ, several `peak` filters). Properties are optional; the defaults are listed.

The **movable** column lists the values a project parameter can change with `effect "bus" "kind" "value" curve`. When a bus has several effects of a kind, a parameter moves the first one.

### Filters and EQ

| Effect | Properties (default) | Movable |
|---|---|---|
| `lowpass` | `cutoff=` Hz (20000), `q=` (0.707) | `cutoff`, `q` |
| `highpass` | `cutoff=` Hz (20), `q=` (0.707) | `cutoff`, `q` |
| `lowshelf` | `freq=` Hz (200), `gain=` dB (0) | `freq`, `gain` |
| `highshelf` | `freq=` Hz (5000), `gain=` dB (0) | `freq`, `gain` |
| `peak` | `freq=` Hz (1000), `gain=` dB (0), `q=` (0.707) | `freq`, `gain`, `q` |

`lowpass` keeps the lows and cuts above the cutoff (muffled, behind a wall, underwater); `highpass` does the opposite (a radio, a phone). An EQ is a row of these:

```kdl
bus "Voice" {
    highpass cutoff=100
    peak freq=3000 gain=3 q=1.2
    highshelf freq=8000 gain=-4
}
```

A higher `q` makes a narrower `peak` and a sharper corner on `lowpass` and `highpass`. Frequency changes from a parameter glide over about 20 ms; gain and `q` changes apply at once.

### Dynamics

| Effect | Properties (default) | Movable |
|---|---|---|
| `compressor` | `sidechain=` bus (its own), `threshold=` dB (-18), `ratio=` (2, at least 1), `attack=` ms (2), `release=` ms (60) | none |
| `limiter` | `ceiling=` dB (-0.3) | none |

#### `compressor`

Turns the bus down when the level goes above `threshold`. With `sidechain=`, it listens to another bus instead: `compressor sidechain="SFX"` on the music bus lowers the music while sound effects play (ducking).

#### `limiter`

Keeps peaks under `ceiling`. Put it last on `Master`.

### Time and space

| Effect | Properties (default) | Movable |
|---|---|---|
| `reverb` | `room=` (0.5), `damping=` (0.5), `wet=` (0.2), `dry=` (1) | none |
| `delay` | `time=` ms (250, 1 to 4000), `feedback=` (0.35, 0 to 0.95), `wet=` (0.3), `dry=` (1) | `time`, `feedback`, `wet`, `dry` |

`wet` and `dry` are the levels of the effect and the original. A `delay` echoes after `time`, each echo `feedback` times the one before. Moving `time` while echoes sound jumps and can click.

### Color

| Effect | Properties (default) | Movable |
|---|---|---|
| `distortion` | `drive=` dB (12), `mix=` (1) | `drive`, `mix` |
| `bitcrush` | `bits=` (8, 1 to 24), `rate=` Hz (11025), `mix=` (1) | `bits`, `rate`, `mix` |
| `chorus` | `rate=` Hz (0.8), `depth=` ms (5, up to 20), `mix=` (0.5) | `rate`, `depth`, `mix` |
| `flanger` | `rate=` Hz (0.25), `depth=` ms (2, up to 20), `feedback=` (0.5, -0.95 to 0.95), `mix=` (0.5) | `rate`, `depth`, `feedback`, `mix` |

`mix` blends the effect with the original (0 is off, 1 is fully the effect).

- `distortion` drives the sound into soft clipping; more `drive` is harsher. The output stays within the input's full scale.
- `bitcrush` lowers the bit depth and the sample rate, for retro or broken sounds.
- `chorus` and `flanger` sweep a short delay: `chorus` thickens, `flanger` gives a jet-like sweep. The right channel's sweep runs a quarter turn behind the left's, for width.

### Readout

| Effect | Properties | Movable |
|---|---|---|
| `spectrum` | none | none |

Lets the game read band levels of the bus at that point (for visuals that pulse with the music):

```gdscript
var bands = cw.spectrum("Music", 16, 40.0, 16000.0)  # 16 bands, log spaced; about 1.0 for a full-scale sine
```

## Example: moving effects from the game

```kdl
bus "Music" { lowpass; distortion drive=0 mix=0 }
param "hurt" default=0 {
    effect "Music" "distortion" "mix" 0 0 1 0.6
    effect "Music" "distortion" "drive" 0 0 1 18
    lowpass "Music" 0 20000 1 3000
}
```

```gdscript
cw.set_project_param("hurt", 1.0 - player.health / player.max_health)
```
