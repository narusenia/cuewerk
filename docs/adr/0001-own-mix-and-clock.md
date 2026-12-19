# ADR-0001: Own the mix and the clock in a standalone middleware

- Status: Accepted
- Date: 2026-12-20

## Context

The first game, a rhythm game in Godot, keeps its beat clock on top of Godot's audio: `AudioStreamSynchronized` for parts, the playback position for beats, and a frame-timed switch to the outro, which can land up to one frame late. `AudioStreamInteractive` would switch exactly but gives no playback position. Its Unity version needs the same behaviour, and the music system should be usable by other games.

## Decision

- cuewerk is a standalone middleware that mixes audio itself and counts time in the samples it renders.
- It serves three aims at once: share song data and behaviour between Godot and Unity, fill Godot's gaps (sample-exact switches, playback position), and stand as its own product.
- Rejected: a thin runtime over each engine's own audio (the one-frame delay in Godot remains, and behaviour differs per engine).

## Consequences

- Godot's and Unity's audio features are not used for music timing; cuewerk must do decoding, mixing and effects itself (ADR-0003, ADR-0010).
