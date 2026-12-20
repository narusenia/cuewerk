# 4. Sound effects

A `sound` is a sound effect the game plays at once: a UI click, a footstep, an explosion. Sounds play through cuewerk's buses, so they can duck the music ([compressor](06-buses-and-effects.md#compressor)).

```kdl
sound "click" "ui/click.wav" bus="SFX" gain=-3
```

The game plays it with `play_sound("click")`.

## `sound`

| Property | Default | Meaning |
|---|---|---|
| second argument | | The file, for a sound with one file. |
| `bus=` | `"Master"` | Bus it plays on. |
| `gain=` | 0 | Volume in dB. |
| `near=` | 1 | For positioned plays: full volume up to this distance. |
| `far=` | none | For positioned plays: silent from this distance on, fading in a straight line from `near=`. Without it, distance does not fade the sound. |
| `order=` | `"random"` | How a sound with several files picks one, below. |
| `seed=` | random | Seed for the picks and draws; the same seed gives the same sequence. |
| `loop=` | `#false` | `#true` repeats the sound until it is stopped. |

Up to 64 sounds can play at once; a play beyond that is dropped.

`play_sound` and `play_sound_at` return an id. `stop_sound(id, fade_secs)` stops that sound, fading out (0.05 s by default); a looping sound plays until then. When a sound ends or is stopped, the game gets `sound_ended(id)` (Unity: `OnSoundEnded`). A sound still playing when the project is reloaded or switched goes on if the new project has a sound of the same name.

## Variations: footsteps and the like

A sound can have several files and vary its volume and pitch on every play, so repeated sounds do not sound mechanical:

```kdl
sound "step" order="shuffle" bus="SFX" {
    file "steps/grass1.wav"
    file "steps/grass2.wav"
    file "steps/grass3.wav"
    file "steps/grass4.wav"
    gain -4 0       // dB, drawn per play and added to gain=
    pitch -1.5 1.5  // semitones, drawn per play
}
```

| Child | Meaning |
|---|---|
| `file "path"` | One variation. Give one or more (or the second argument for a single file). |
| `gain lo hi` | A volume in dB drawn on each play, added to `gain=`. One number means a fixed value. |
| `pitch lo hi` | A pitch shift in semitones drawn on each play. Pitch changes speed too, like a record. One number means a fixed value. |

How `order=` picks the file:

| `order=` | Picks |
|---|---|
| `random` | any file but the one played last |
| `shuffle` | every file once in a random order, then a new order; the same file never plays twice in a row |
| `sequence` | the files in the order written, round and round |

A sound with `pitch` must be short enough to be held in memory (10 seconds or less); loading fails otherwise.

## Positioned sounds

A sound can play at a place in the world. cuewerk pans it left or right by which side of the listener it is on, and fades it by distance between `near=` and `far=`.

```kdl
sound "torch" "amb/torch.wav" near=2 far=25
```

```gdscript
cw.set_listener(camera.global_position, camera.global_transform.basis.x)  # every frame
var id = cw.play_sound_at("torch", torch.global_position)
cw.move_sound(id, torch.global_position)                                 # while it plays
```

| Call | Does |
|---|---|
| `set_listener(position, right)` | Where the listener is and which way is its right (for a camera: its right vector). Playing positioned sounds follow at once. Call it every frame. |
| `play_sound_at(sound, position)` | Plays the sound at a position. Returns an id for `move_sound` and `stop_sound`, or -1. |
| `move_sound(id, position)` | Moves a playing sound. Nothing happens once it has ended. |

A [`CuewerkSpeaker3D` and `CuewerkListener3D`](12-scene-objects.md) do these calls for you.

Panning is constant-power: a sound straight ahead or behind plays at -3 dB on each side. There is no up and down, no front and back, and no Doppler or occlusion.

## Project sounds and cues

Sounds belong to the project, not to a cue, so they play with or without music. For a one-shot that must land on the music's beat, use a [stinger](03-music.md#stingers) instead.
