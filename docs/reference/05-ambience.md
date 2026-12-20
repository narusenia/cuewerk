# 5. Ambience

An `ambience` is the sound of a place: looping beds (wind, rain, a crowd) and random one-shots (birds, creaks, distant thunder), changed by state or parameter. It plays like a cue (`play`, `set_state`, `set_param`, `stop`), but has no tempo: its fades and intervals are in seconds.

```kdl
ambience "forest" bus="Ambience" state="day" {
    bed "wind" "amb/wind.wav" gain=-6
    bed "night_insects" "amb/insects.wav" gain=-10
    scatter "birds" {
        file "amb/bird1.wav"; file "amb/bird2.wav"; file "amb/bird3.wav"
        interval 2 8
        gain -12 -3
        pitch -2 2
        pan -0.8 0.8
    }
    scatter "owl" {
        file "amb/owl.wav"
        interval 10 30
    }
    state "day" play="wind,birds" fade=3
    state "night" play="wind,night_insects,owl" fade=5
    param "rain" { volume "wind" 0 -6 1 0 }
}
```

## `ambience`

| Property | Default | Meaning |
|---|---|---|
| `bus=` | `"Master"` | Bus it plays on. |
| `state=` | none | The state it starts in, at once. Without it, every bed and scatter plays. |
| `seed=` | random | Seed for the scatters; the same seed plays the same way every time. |

An ambience sends no beat, bar or section events.

## `bed`

```kdl
bed "rain" "amb/rain.wav" gain=-4
```

A looping layer. It loops on its own length, without a seam, so beds of different lengths drift against each other and the mix does not repeat. `gain=` is in dB.

## `scatter`

Random one-shots, drawn again for every play.

| Child | Default | Meaning |
|---|---|---|
| `file "path"` | required | A file to pick from. Give one or more; each play picks one at random. |
| `interval lo hi` | 1 | Seconds from one start to the next. |
| `gain lo hi` | 0 | Volume in dB. |
| `pitch lo hi` | 0 | Pitch in semitones (changes speed as well). |
| `pan lo hi` | 0 | Position from -1 (left) to 1 (right). |

Each range takes one number (fixed) or two (`lo hi`, drawn evenly between). Scatter files must be short enough to be held in memory (10 seconds or less). Up to 32 one-shots sound at once per ambience.

Inside a [cue](03-music.md#beat-snapped-one-shots-scatter), a scatter can also take `at="beat"` to land on the music's beat.

## States

```kdl
state "night" play="wind,night_insects,owl" fade=5
```

| Property | Default | Meaning |
|---|---|---|
| `play=` | required | The beds and scatters that sound in this state, comma-separated. All others fade out. |
| `fade=` | 0 | Crossfade length in seconds. |

States change at once (there is no beat to wait for).

## Parameters

Work as in a cue ([Parameters](03-music.md#parameters)): `volume "layer" curve` moves a bed's or scatter's volume, `lowpass curve` filters the whole ambience.

## Ambience together with music

An ambience and a cue are separate players: play both and drive each by its own id. Put them on separate buses to balance or duck them against each other.
