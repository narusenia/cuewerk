# ADR-0018: Scene objects on top of the engine API

- Status: Accepted
- Date: 2026-12-20

## Context

Driving cuewerk took code: making the engine node or component, loading the project, keeping player ids, calling `set_listener` and `move_sound` every frame. Most games want to place sounds and music in the scene and wire a few states.

## Decision

- Godot nodes (`CuewerkCue`, `CuewerkSpeaker3D`, `CuewerkListener3D`, `CuewerkZone3D`) and Unity components of the same roles, written in each binding on top of the existing API; the core gains only looping sounds, `stop_sound` and a sound-ended event.
- One engine instance per game, found or made on first use; the project comes from a Godot project setting or the Unity component's field.
- `play_cue` returns a player object with the player calls and events without ids, and a wait for a bar (`await` in Godot, a coroutine yield in Unity).
- Editor name pickers read the project's KDL through the core (`listing`), so the names match `cuewerk check`.
- Rejected: a scene-object layer in the core shared by both engines (each engine's node model and editor differ); 2D variants now (no game needs them yet).

## Consequences

- Zones are spheres around the listener; other shapes are game code.
- Pickers cannot read packs; they read the KDL in the editor.
