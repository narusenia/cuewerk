# ADR-0011: Ambience reuses the music model; position is pan and distance only

- Status: Accepted
- Date: 2026-12-20

## Context

Games need ambience as well as music: the first game's field has room ambience and plans background music played in town.

## Decision

- Ambience has looping beds, randomized one-shots and crossfades by state or parameter, reusing the sections, parts, states and parameters of ADR-0008.
- Randomized one-shots can snap to a cue's beat.
- Positional sound is limited to left/right panning and distance attenuation.
- Rejected: full 3D audio like the engines' own (overlaps with the engines and is a large build).

## Consequences

- Randomized one-shots take a seed so tests and replays are reproducible.
