# ADR-0002: Pluggable output: engine-fed and direct to device

- Status: Accepted
- Date: 2026-12-20

## Context

Feeding the engine's mixer keeps the engine's bus graph and works wherever the engine does. Playing straight to the OS device gives control over latency, which matters for a rhythm game on Android, where Unity's latency is a known problem.

## Decision

- The core stops at filling a buffer. Output backends are pluggable.
- Two backends are built: engine-fed (Godot GDExtension `AudioStream`; Unity `OnAudioFilterRead` or a native audio plugin) and direct to device (cpal).
- Rejected: only one of the two.

## Consequences

- Direct output means every sound, sound effects included, must go through cuewerk for ducking to work (ADR-0003).
- Device output comes after the Godot integration (roadmap v0.5).
