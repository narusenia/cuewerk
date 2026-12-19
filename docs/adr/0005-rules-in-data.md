# ADR-0005: Arrangement rules in data, with direct calls kept

- Status: Accepted
- Date: 2026-12-20

## Context

The first game's music clock is driven from code (`at_bar`, `set_part`, `play_outro`), while its song files already hold per-state layers and outro boundaries. Writing the arrangement in code would mean writing it twice, once per engine.

## Decision

- Arrangement rules live in data. The game calls `play`, `set_state` and `set_param`.
- Direct calls matching `at_bar`, `set_part`, `play_outro` and `duck` remain as an escape hatch.
- Beat and bar events always go back to the game.
- Rejected: code-only control, as `Conductor` does now.

## Consequences

- The same arrangement works in Godot and Unity without duplicated game code.
