# ADR-0003: Own buses and effects

- Status: Accepted
- Date: 2026-12-20

## Context

The first game uses Godot buses for ducking (a compressor on Music keyed by SFX), room reverb, a muffling low-pass, a limiter and a spectrum readout. With direct device output there is no engine bus graph.

## Decision

- cuewerk has its own buses with volume and sends, and starts with the effects that game uses: sidechain compressor, low-pass, reverb, limiter, spectrum readout.
- Sound effects play through cuewerk too.
- Rejected: leaving effects to the engine (ducking is lost with direct output, and the mix differs between Godot and Unity).

## Consequences

- Godot and Unity sound the same.
- cuewerk must implement or borrow a reverb and a compressor.
