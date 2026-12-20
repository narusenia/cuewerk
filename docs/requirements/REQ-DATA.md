# DATA requirements (source data and the development loop)

## REQ-DATA-001: KDL format

| Item | Value |
|------|-------|
| ID | REQ-DATA-001 |
| Priority | Must |
| Status | Done |

### Description

- Cues, sections, parts, states, parameters, stingers, ambience, buses and effects are written in KDL (ADR-0007).
- The format carries a version; a newer version is an error.
- Errors name the file, the line and what is wrong.

### Acceptance criteria

- [x] `cargo test`: a song with intro, loop, outro and per-state layers, written in KDL, loads.
- [x] `cargo test`: a broken file yields an error with file, line and reason.

### Dependencies

- None

## REQ-DATA-002: Direct loading without a build

| Item | Value |
|------|-------|
| ID | REQ-DATA-002 |
| Priority | Must |
| Status | Done |

### Description

- In development, the runtime reads KDL and WAV/FLAC as they are, with no build or reimport (ADR-0006).

### Acceptance criteria

- [x] A cue plays from a folder of KDL and WAV files with no prior build step.

### Dependencies

- REQ-DATA-001, REQ-CORE-004

## REQ-DATA-003: Hot reload

| Item | Value |
|------|-------|
| ID | REQ-DATA-003 |
| Priority | Must |
| Status | Done |

### Description

- Saving a KDL or sound file updates the running game.
- A playing cue switches to the new content keeping its position.
- A broken save keeps the old content playing and reports the error.

### Acceptance criteria

- [x] While a game runs, editing and saving a cue's KDL changes what is heard without restarting. (Checked with `cuewerk play`; Godot `hot_reload`, Unity `hotReload` and `cw_reload` run the same code.)
- [x] `cargo test`: reloading a broken file keeps the previous content and returns the error (`tests/reload.rs`).

### Dependencies

- REQ-DATA-002

## REQ-DATA-004: Name checks

| Item | Value |
|------|-------|
| ID | REQ-DATA-004 |
| Priority | Must |
| Status | Done |

### Description

- `cuewerk check` finds broken references (parts or files that do not exist).
- Constants for cue, state and parameter names are generated for GDScript and C#.
- In development, a call with an unknown name raises an error.

### Acceptance criteria

- [x] `cuewerk check` fails on a cue that names a missing part or file.
- [x] The generated GDScript and C# constants compile in their engines (checked by hand in Godot 4.8 and Unity 6000.7, with non-ASCII and clashing names).

### Dependencies

- REQ-DATA-001

## REQ-DATA-005: Shipping build

| Item | Value |
|------|-------|
| ID | REQ-DATA-005 |
| Priority | Should |
| Status | Done |

### Description

- For release only, data and sounds are packed into one `.cwp` file: Ogg Vorbis or FLAC, with optional encryption (ADR-0016).

### Acceptance criteria

- [x] A packed build plays the same cues as the source folder: FLAC packs render the same audio; Vorbis packs keep the same length and events (`tests/pack.rs`).
- [x] A pack encrypted with a key does not load without it, and loads with it (`tests/pack.rs`).

### Dependencies

- REQ-DATA-002

## REQ-DATA-006: Format-preserving saves

| Item | Value |
|------|-------|
| ID | REQ-DATA-006 |
| Priority | Should |
| Status | Draft |

### Description

- Saving from the editor keeps hand-written comments and formatting (kdl-rs) (ADR-0007).

### Acceptance criteria

- [ ] `cargo test`: after an edit and save, the diff contains only the changed values.

### Dependencies

- REQ-DATA-001

