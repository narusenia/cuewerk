# ADR-0008: Sections, parts, parameters and stingers, with five transition timings

- Status: Accepted
- Date: 2026-12-20

## Context

The first game needs an intro, loop and outro, layered parts per battle state, outro boundaries every N bars, beat-aligned one-shots, and field music that changes with room depth.

## Decision

- A cue has sections (horizontal), parts (vertical), parameters from 0 to 1 with linear or piecewise-linear curves, and stingers.
- Switch timings: immediately, next beat, next bar, every N bars, end of section. Crossfades take a length only.
- Rejected: transition segments from the start (deferred, REQ-MUSIC-007).

## Consequences

- That game's current intro → loop → outro is a special case of sections.
