# Requirements: cuewerk

## Overview

cuewerk is an interactive music middleware for games, written in Rust, in the spirit of CRI ADX but without its friction. It owns the mix and the clock: it plays music and sound effects with sample-accurate transitions, and drives sections, layers, parameters and ambience from text data, so that the same song behaves and sounds the same in Godot and Unity. Its first users are a rhythm game in Godot and its Unity version; it is meant to be usable by other games as well.

- **Sample-accurate music**: sections, layers and stingers switch on exact beats and bars, and the game reads a smooth, latency-compensated song position with timestamped beat events.
- **Same data, every engine**: one KDL description of a song drives Godot (GDExtension) and Unity (C#), through cuewerk's own buses and effects, so both sound the same.
- **No build step in development**: the runtime reads KDL and WAV/FLAC directly, reloads them while the game runs, and catches names that do not match the game code.
- **Living ambience**: looping beds, randomized one-shots and state- or parameter-driven crossfades, optionally on the music's beat.

Decisions and their reasons are recorded in `docs/adr/`.

## Scope

### In scope

- Mixer, clock, events, buses and effects, decoding and streaming, engine and device output (`REQ-CORE`)
- Interactive music: sections, parts, parameters, stingers, direct calls from code (`REQ-MUSIC`)
- Ambience: beds, randomized one-shots, state and parameter crossfades, beat-aligned one-shots, simple panning and distance attenuation (`REQ-AMB`)
- KDL source data, direct loading, hot reload, name checks, shipping build (`REQ-DATA`)
- Godot GDExtension, Unity C#, replacing a Godot game's own music code (`REQ-BIND`)
- Offline render, device play and check commands, editor GUI (`REQ-TOOL`)
- Platforms: macOS (arm64), Windows (x64), Linux; Android and iOS from the mobile stage (v0.4)
- Reference environment for testing: Rust 1.100.1, Godot 4.8 (mise), Unity 6000.7.1f1. Linux is checked by CI build and tests only (GitHub Actions)

### Out of scope

- Web and consoles
- Video playback (the counterpart of CRI Sofdec)
- Full 3D audio (HRTF, occlusion, Doppler)
- Microphone input and voice chat

## Requirements

| ID | Title | Priority | Status |
|----|-------|----------|--------|
| REQ-CORE-001 | Sample-accurate mixer and clock | Must | Done |
| REQ-CORE-002 | Song position and timestamped events | Must | Done |
| REQ-CORE-003 | Buses and effects | Must | Done |
| REQ-CORE-004 | Decoding and streaming | Must | Done |
| REQ-CORE-005 | Engine output | Must | Done |
| REQ-CORE-006 | Device output | Must | Done |
| REQ-CORE-007 | Calibration helper | Should | Done |
| REQ-CORE-008 | Low-latency output on Windows | Should | Draft |
| REQ-MUSIC-001 | Sections | Must | Done |
| REQ-MUSIC-002 | Gapless intro, loop and outro | Must | Done |
| REQ-MUSIC-003 | Parts | Must | Done |
| REQ-MUSIC-004 | Parameters | Must | Done |
| REQ-MUSIC-005 | Stingers | Must | Done |
| REQ-MUSIC-006 | Direct calls from code | Must | Draft |
| REQ-MUSIC-007 | Transition segments | Could | Draft |
| REQ-MUSIC-008 | Cue templates and roles | Should | Draft |
| REQ-AMB-001 | Looping beds | Must | Done |
| REQ-AMB-002 | Randomized one-shots | Must | Done |
| REQ-AMB-003 | State and parameter crossfades | Must | Done |
| REQ-AMB-004 | Beat-aligned one-shots | Should | Done |
| REQ-AMB-005 | Panning and distance attenuation | Should | Done |
| REQ-DATA-001 | KDL format | Must | Done |
| REQ-DATA-002 | Direct loading without a build | Must | Done |
| REQ-DATA-003 | Hot reload | Must | Done |
| REQ-DATA-004 | Name checks | Must | Done |
| REQ-DATA-005 | Shipping build | Should | Done |
| REQ-DATA-006 | Format-preserving saves | Should | Draft |
| REQ-BIND-001 | Godot GDExtension | Must | Done |
| REQ-BIND-002 | Replace a Godot game's own music code | Must | Draft |
| REQ-BIND-003 | Unity C# | Must | Done |
| REQ-BIND-004 | Unity on mobile | Should | Draft |
| REQ-BIND-005 | Same output in Godot and Unity | Should | Done |
| REQ-TOOL-001 | Offline render command | Must | Done |
| REQ-TOOL-002 | Device play command | Must | Done |
| REQ-TOOL-003 | Check command | Must | Done |
| REQ-TOOL-004 | Editor GUI | Should | Draft |
