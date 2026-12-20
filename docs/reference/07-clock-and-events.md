# 7. Clock and events

cuewerk counts the samples it has written to the output; that count is its clock. From it, it tells the game what the player is *hearing* now, with the output latency taken off, smoothed between audio callbacks so it moves evenly every frame. A rhythm game can judge hits against it directly.

## Times

| Call (Godot / Unity) | Returns |
|---|---|
| `heard_time()` / `HeardTime` | Seconds of audio the player hears now, since cuewerk started. Every event's `time` is on this scale. |
| `song_time(player)` / `SongTime(player)` | Seconds into the player's song as heard now: 0 at the cue start, counting on across sections and loops. -1 before the player's first event. |
| `OutputLatency` (Unity) | The output latency being taken off, in seconds. |

The output latency comes from the device with device output, and from the engine otherwise (Godot reports it; for Unity it is estimated from the DSP buffer size). See [limitations](../implementation/limitations.md#device-output-and-the-clock-req-core-006-req-core-002) for how closely each path was measured.

To turn song time into a beat: `beat = song_time * bpm / 60`.

## Events

Events are delivered when they are *heard*, not when they are rendered: a `beat` signal arrives in the frame the player hears that beat. Each carries its exact time on the `heard_time` scale, so the game can place things precisely even though frames are coarser.

| Event | Arguments | When |
|---|---|---|
| `beat` | player, beat, time | Each beat. Beats count from 0 at the cue start and on across sections and loops. |
| `bar` | player, bar, time | Each bar, counted the same way. |
| `section` | player, section, time | A section starts (also when a section loops into itself). |
| `marker` | player, marker, time | A [marker](03-music.md#section) is reached. |
| `scheduled` | player, section, bar | A section change was decided (by a state, `go` or `go_after`) for the head of that bar. Sent when decided, ahead of time. |
| `due` | player, token, time | An `at_bar` request came due. |
| `ended` | player | The player stopped or its last section ended. |
| `reloaded` | error | [Hot reload](11-shipping.md#hot-reload) loaded saved files (error empty) or failed (the old content plays on). |

Ambiences send only `ended`.

## Calibration

Players hear and react with a delay that differs per setup (headphones, TV, Bluetooth). cuewerk does not measure it, but helps the game apply what it measures:

1. Play a click at a steady tempo and record when the player taps, in beats of the click (from `song_time` or event times).
2. `calibration_offset(taps, click_bpm)` returns the offset in seconds that cancels the median tap error.
3. Save it in the game's settings and apply it at start with `set_offset(secs)` / `SetOffset(secs)`. Positive means the player hears late, so heard time and events move later by that much.
