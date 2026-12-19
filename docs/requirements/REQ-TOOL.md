# TOOL requirements (commands and editor)

## REQ-TOOL-001: Offline render command

| Item | Value |
|------|-------|
| ID | REQ-TOOL-001 |
| Priority | Must |
| Status | Done |

### Description

- `cuewerk render <cue.kdl> --ops <ops> -o out.wav` applies a list of timed operations (e.g. `set_state player` at 2.0 s, `set_param danger 0.7` at bar 8) and writes a WAV.
- The CORE, MUSIC and AMB tests build on it.

### Acceptance criteria

- [x] The same inputs always produce the same WAV.

### Dependencies

- REQ-CORE-005, REQ-DATA-001

## REQ-TOOL-002: Device play command

| Item | Value |
|------|-------|
| ID | REQ-TOOL-002 |
| Priority | Must |
| Status | Draft |

### Description

- `cuewerk play <cue.kdl>` plays through the device; a line typed on stdin (an op, as in an ops file) changes states and parameters; the current beat, bar and section are shown. `--tap SOUND` plays a sound on an empty line; `--buffer` sets the callback size.
- `cuewerk latency` reports how closely the heard-time clock follows the OS clock.
- Used for manual checks until the editor exists.

### Acceptance criteria

- [ ] On macOS and Windows, a key press changes the state on the next allowed boundary, and the display follows the beat. (macOS checked; Windows not yet.)

### Dependencies

- REQ-CORE-006

## REQ-TOOL-003: Check command

| Item | Value |
|------|-------|
| ID | REQ-TOOL-003 |
| Priority | Must |
| Status | Draft |

### Description

- The entry point for REQ-DATA-004: `cuewerk check` and constant generation.

### Acceptance criteria

- [ ] `cuewerk check` exits non-zero on broken references and zero on clean data.

### Dependencies

- REQ-DATA-004

## REQ-TOOL-004: Editor GUI

| Item | Value |
|------|-------|
| ID | REQ-TOOL-004 |
| Priority | Should |
| Status | Draft |

### Description

- Shows waveforms on a bar grid with sections, parts, states and parameters; edits them while playing; saves to KDL (REQ-DATA-006).
- UI library: Rune, GPUI or egui (TBD).

### Acceptance criteria

- [ ] An edit saved from the editor reaches the running game, and the KDL diff contains only the changed values.

### Dependencies

- REQ-DATA-003, REQ-DATA-006, REQ-TOOL-002

