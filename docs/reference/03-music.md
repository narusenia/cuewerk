# 3. Music

A `cue` is a piece of interactive music. This chapter covers everything that can go inside one.

```kdl
cue "battle" bpm=128 meter=4 bus="Music" title="Battle theme" {
    section "intro" next="loop" { part "all" "intro.wav" }
    section "loop" next="loop" exit="every 4" {
        part "drums" "loop_drums.wav" gain=-6
        part "bass" "loop_bass.wav"
        part "lead" "loop_lead.wav"
        marker "drop" bar=8
    }
    section "outro" { part "all" "outro.wav" }

    state "calm" parts="bass" fade=2
    state "fight" parts="drums,bass,lead" at="beat" fade=0.5
    state "won" section="outro"

    param "danger" default=0 {
        volume "lead" 0 -80 0.5 -6 1 0
        lowpass 0 2000 1 20000
    }

    stinger "hit" "stingers/hit.wav" gain=-3 bus="SFX"
}
```

## `cue`

| Property | Default | Meaning |
|---|---|---|
| `bpm=` | required | Tempo in beats per minute. Fixed for the whole cue. |
| `meter=` | 4 | Beats per bar. |
| `bus=` | `"Master"` | Bus the cue plays on. |
| `seed=` | random | Seed for the cue's random one-shots ([scatter](#beat-snapped-one-shots-scatter)); the same seed plays the same way every time. |
| anything else | | Kept as metadata for the game (`title=`, `composer=`). |

The argument is the cue's name. A cue needs at least one section; it starts from the first one written.

## `section`

```kdl
section "loop" next="loop" exit="every 4" { ... }
```

| Property | Default | Meaning |
|---|---|---|
| `next=` | none | The section that follows when this one ends. Without it, the cue ends after this section. A section can name itself to loop. |
| `exit=` | `"end"` | The default [timing](01-concepts.md#timings) for leaving this section when a state or `go` does not give one. `"every 4"` lets the music leave only on 4-bar phrases. |

Inside a section:

- `part "name" "file.wav" gain=-3`: one file per part. `gain=` is in dB (default 0). Every file of a section must be the same length, and that length must be a whole number of bars at the cue's tempo. Files are joined without a gap: the loop point and the jump into the next section are exact to the sample.
- `marker "name" bar=8`: a point the game is told about (a `marker` event) when it is heard. `bar=` counts from 0 at the section start.

A part does not have to appear in every section. A part that a section does not list is silent there.

## States

A state is a situation the game names with `set_state(player, "calm")`. The data decides what it does.

```kdl
state "calm" parts="bass" fade=2
state "won" section="outro" at="bar"
state "boss" parts="drums,bass,lead" section="loop" at="every 4" fade=1
```

| Property | Default | Meaning |
|---|---|---|
| `parts=` | none | The parts that play in this state, comma-separated. Parts listed in *any* state's `parts=` are turned on or off by states; other parts are left alone. |
| `section=` | none | The section to move to. |
| `at=` | parts: `"bar"`; section: the playing section's `exit=` | When the change happens ([timings](01-concepts.md#timings)). |
| `fade=` | 0 | Crossfade length in beats, for parts and for the section change. |

A state with `section=` sends a `scheduled` event naming the bar the switch will happen on, so the game can prepare for it.

## Parameters

A cue parameter is a number the game sets per player with `set_param(player, "danger", 0.7)`. Its children map it through [curves](#curves):

| Target | Arguments | Moves |
|---|---|---|
| `volume` | part, curve | the part's volume in dB |
| `lowpass` | curve | the cutoff in Hz of a low-pass filter on the whole cue (added when a parameter uses it) |

```kdl
param "danger" default=0 {
    volume "lead" 0 -80 0.5 -6 1 0   // silent at 0, -6 dB at 0.5, full at 1
    lowpass 0 2000 1 20000
}
```

Cutoff changes glide over about 20 ms, so sweeps do not crackle.

## Curves

A curve is pairs of numbers `x y x y ...`, with `x` going up. Between points the value is interpolated in a straight line; below the first point it stays at the first `y`, above the last at the last `y`. Two points make a straight line; more make a bent one.

```kdl
volume "lead" 0 -80 1 0           // straight: -80 dB at 0 to 0 dB at 1
volume "lead" 0 -80 0.3 -12 1 0   // rises fast, then slowly
```

## Stingers

```kdl
stinger "hit" "stingers/hit.wav" gain=-3 bus="SFX"
```

A one-shot the game plays over the music with `stinger(player, "hit", "beat")`, landing exactly on the next beat, bar or other [timing](01-concepts.md#timings). `bus=` defaults to the cue's bus. Stingers are not ducked by `duck`. Up to 16 can sound at once per player.

## Beat-snapped one-shots (`scatter`)

A `scatter` plays random one-shots on its own, as in an [ambience](05-ambience.md#scatter); inside a cue it can also snap each one to the beat or bar:

```kdl
scatter "shaker" at="beat" {
    file "perc/shaker1.wav"; file "perc/shaker2.wav"
    interval 2 6
    gain -6 0
}
```

With `at=`, each one-shot waits for the next beat (or bar, or other timing) after its drawn time, so it lands in time with the music. The scatter is also a part: name it in a state's `parts=` to turn it on and off. All children are described in [Ambience](05-ambience.md#scatter).

## Direct calls

For what the data cannot know, the game can drive a player directly. Each binding has these calls (Godot names shown; Unity uses the same names in PascalCase):

| Call | Does |
|---|---|
| `go(player, section, timing, fade_beats)` | Moves to a section. An empty timing uses the playing section's `exit=`. |
| `go_after(player, section, earliest_bar, timing)` | Moves at the first allowed boundary at or after a bar, for example "the outro, but not before bar 16". The chosen bar arrives as a `scheduled` event. |
| `set_part(player, part, on, fade_beats, timing)` | Fades one part in or out. Empty timing means `now`. |
| `stinger(player, stinger, timing)` | Plays a stinger. Empty timing means `now`. |
| `duck(player, db, hold_beats, release_beats, timing)` | Drops the cue by `db` at the timing, holds, then recovers over the release. |
| `at_bar(player, bar, token)` | Sends a `due` event with `token` when the head of the bar is heard (at once if it has passed). |
| `seek(player, secs)` | Jumps to a song time along the default path (first section, then each `next`), for example to skip the intro. Playing stingers and one-shots stop. |
| `stop(player)` | Stops at once and sends `ended`. |

## Limits

- Tempo and meter are fixed per cue.
- Up to 32 players at once.
- A section's files must be whole bars; up to 2 ms off is tolerated.
