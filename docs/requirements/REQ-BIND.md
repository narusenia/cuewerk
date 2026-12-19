# BIND requirements (engine bindings)

## REQ-BIND-001: Godot GDExtension

| Item | Value |
|------|-------|
| ID | REQ-BIND-001 |
| Priority | Must |
| Status | Draft |

### Description

- In Godot 4.8, cuewerk is a node; GDScript calls `play`, `set_state`, `set_param` and the REQ-MUSIC-006 operations (gdext) (ADR-0004).
- Beat, bar, marker and section events arrive as signals carrying their heard time.
- Output is either fed into Godot's mixer or sent straight to the device (selectable from v0.5).
- Builds for macOS, Windows and Linux.

### Acceptance criteria

- [x] A Godot 4.8 test scene plays a cue and receives beat signals.
- [x] The extension builds for macOS, Windows and Linux (Linux in CI).

- [ ] Direct device output can be chosen from Godot (v0.5).

### Dependencies

- REQ-CORE-005, REQ-MUSIC-006

## REQ-BIND-002: Replace rhythema's audio code

| Item | Value |
|------|-------|
| ID | REQ-BIND-002 |
| Priority | Must |
| Status | Draft |

### Description

- rhythema's `Conductor`, `BeatClock`, `BeatSound`, `AudioBuses` and `.song` files are replaced by cuewerk.

### Acceptance criteria

- [ ] rhythema's `mise run test` and `mise run sync-test` pass.
- [ ] The up-to-one-frame delay of the loop-to-outro switch (rhythema ADR-0018) is gone, checked by an offline render or a recording.

### Dependencies

- REQ-BIND-001, REQ-CORE-003, REQ-MUSIC-002

## REQ-BIND-003: Unity C#

| Item | Value |
|------|-------|
| ID | REQ-BIND-003 |
| Priority | Must |
| Status | Draft |

### Description

- In Unity 6000.7.1f1, C# has the same operations and events as REQ-BIND-001, through a C ABI and P/Invoke (csbindgen).
- Installed as a UPM package.
- Whether engine output goes through `OnAudioFilterRead` or a native audio plugin is TBD.

### Acceptance criteria

- [ ] Rhythma plays a cue and receives beat events in the Unity editor.
- [ ] The package installs into Rhythma through UPM.

### Dependencies

- REQ-CORE-005, REQ-MUSIC-006

## REQ-BIND-004: Unity on mobile

| Item | Value |
|------|-------|
| ID | REQ-BIND-004 |
| Priority | Must |
| Status | Draft |

### Description

- Rhythma built for Android and iOS plays through cuewerk.

### Acceptance criteria

- [ ] Rhythma builds and plays on Android and iOS devices.
- [ ] On an Android device, the output latency through Unity and through direct device output is measured and recorded.

### Dependencies

- REQ-BIND-003, REQ-CORE-006

## REQ-BIND-005: Same output in Godot and Unity

| Item | Value |
|------|-------|
| ID | REQ-BIND-005 |
| Priority | Should |
| Status | Draft |

### Description

- The same KDL and the same sequence of operations give the same audio in both engines.

### Acceptance criteria

- [ ] A test renders the same input through both bindings and the outputs match sample for sample (see limitations on floating point).

### Dependencies

- REQ-BIND-001, REQ-BIND-003

