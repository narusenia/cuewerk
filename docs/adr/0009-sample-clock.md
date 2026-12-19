# ADR-0009: Clock from rendered samples, with interpolated heard time and timestamped events

- Status: Accepted; the interpolation is refined by ADR-0014
- Date: 2026-12-20

## Context

Rhythm judgement needs a song position that is exact, survives loops and section switches, and rises smoothly between audio callbacks. Unity's `dspTime` advances in steps; Godot's playback position resets on loops and is unavailable with `AudioStreamInteractive`.

## Decision

- Time comes from the number of samples cuewerk has rendered.
- cuewerk returns mixer time and heard time (minus output latency and the player's offset), interpolated from the OS monotonic clock.
- Beat, bar, marker and section events go to the game through a lock-free queue, stamped with their heard time; the game judges against these times, not the frame they arrive on.
- The game measures and stores the calibration offset; cuewerk only offers the median helper.
- Rejected: the engine's playback position or `dspTime` as the time base.

## Consequences

- With engine-fed output, heard time is only as accurate as the engine's reported latency (limitations).
