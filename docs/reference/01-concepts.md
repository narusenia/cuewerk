# 1. Concepts

cuewerk plays all of a game's music and sound through its own mixer, so it always knows which sample is playing. The game loads a **project** (one KDL file), then plays **cues** and changes them by name.

## The pieces

| Piece | What it is | Written as |
|---|---|---|
| Project | One KDL file: buses, project parameters, sound effects, cues and ambiences. The game loads one at a time. | the file |
| Cue | A piece of interactive music with a tempo and meter. Playing one gives a **player id**. | `cue` |
| Section | A stretch of a cue (intro, loop, outro). Each section is a whole number of bars and names the section that follows it. | `section` |
| Part | A layer of a cue (drums, bass). Each section plays one file per part; all files of a section are the same length. | `part` |
| State | A named situation the game switches to ("calm", "won"). The data says what it means: which parts play, which section comes next, when and how fast. | `state` |
| Parameter | A number from the game (usually 0 to 1) mapped through curves to volumes, filter cutoffs or effect values. | `param` |
| Stinger | A one-shot played on top of a cue, on a beat or bar. | `stinger` |
| Sound | A sound effect, played at once, optionally at a position in the world. | `sound` |
| Ambience | Looping beds and random one-shots that change by state, without a tempo. | `ambience` |
| Bus | A mix channel with volume, effects and a destination. Everything ends at `Master`. | `bus` |

## States first, direct calls when needed

The game should mostly say *what is happening* (`set_state(id, "calm")`, `set_param(id, "danger", 0.7)`) and leave *how it sounds* to the data, so a composer can change transitions without touching code. For things the data cannot know, the game can also call directly: move to a section, turn a part on or off, duck, play a stinger, or get told when a bar arrives ([Music](03-music.md#direct-calls)).

## Units

| Quantity | Unit |
|---|---|
| Volume, gain | dB (0 is unchanged, -6 is about half) |
| Fades, holds, releases in a cue | beats of that cue |
| Fades and intervals in an ambience | seconds |
| Positions in a cue | beats and bars, counted from 0 at the cue start and on across sections and loops |
| Markers | bars within their section, from 0 |
| Times the game reads | seconds (see [Clock and events](07-clock-and-events.md)) |
| Frequencies | Hz |

## Timings

When a change happens is a **timing**, measured inside the playing section:

| Timing | Takes effect |
|---|---|
| `now` | at once |
| `beat` | on the next beat |
| `bar` | on the next bar |
| `every N` (or `every:N`) | on the next bar that is a multiple of N bars from the section start |
| `end` | when the section ends |

## Files

Music, stingers and sounds are WAV, FLAC or Ogg Vorbis files. Files are read straight from disk with no build step; a file longer than 10 seconds streams from disk, a shorter one is held in memory. Files at another sample rate are converted once when loaded. Paths in the KDL file are relative to that file.

## Threads

The game thread sends commands; the audio thread renders. Every call returns at once, and a change lands on the exact sample the timing names, whatever the game's frame rate. Events (beats, bars, sections) come back stamped with the time they are heard.
