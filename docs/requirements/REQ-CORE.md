# CORE requirements (mixer, clock, buses, decoding and output)

## REQ-CORE-001: Sample-accurate mixer and clock

| Item | Value |
|------|-------|
| ID | REQ-CORE-001 |
| Priority | Must |
| Status | Draft |

### Description

- cuewerk mixes everything itself and counts time in the samples it has rendered (ADR-0001, ADR-0009).
- The audio thread never allocates, locks or does I/O (`.agents/rules/realtime-audio.md`).

### Acceptance criteria

- [ ] `cargo test`: a transition scheduled for the head of bar N starts exactly at sample N × (samples per bar).
- [ ] `cargo test`: rendering runs under an allocation guard (e.g. assert_no_alloc) without tripping it.

### Dependencies

- None

## REQ-CORE-002: Song position and timestamped events

| Item | Value |
|------|-------|
| ID | REQ-CORE-002 |
| Priority | Must |
| Status | Draft |

### Description

- Returns the mixer time and the heard time (mixer time minus output latency and the player's calibration offset), as rhythema's `mix_time()` and `song_time()` do today.
- Between audio callbacks, the position is interpolated from the OS monotonic clock so it rises smoothly.
- Beat, bar, marker and section events reach the game through a lock-free queue, each with the heard time it happens at.
- The game measures, stores and passes in the calibration offset.

### Acceptance criteria

- [ ] `cargo test`: with jittered callback intervals, the interpolated position never goes backwards.
- [ ] `cargo test`: the time attached to each beat and bar event is exact to the sample.

### Dependencies

- REQ-CORE-001

## REQ-CORE-003: Buses and effects

| Item | Value |
|------|-------|
| ID | REQ-CORE-003 |
| Priority | Must |
| Status | Draft |

### Description

- Buses with volume and sends, and these effects: sidechain compressor (ducking), low-pass filter, reverb, limiter, spectrum readout (ADR-0003).
- Sound effects play through cuewerk too, so ducking works with any output.

### Acceptance criteria

- [ ] `cargo test`: in an offline render, the Music bus level drops only while the SFX bus is sounding (the pass threshold in dB is TBD, see limitations).
- [ ] The spectrum readout returns band levels for a bus.

### Dependencies

- REQ-CORE-001

## REQ-CORE-004: Decoding and streaming

| Item | Value |
|------|-------|
| ID | REQ-CORE-004 |
| Priority | Must |
| Status | Draft |

### Description

- Reads WAV and FLAC. Decoders are pluggable so a shipping format can be added later (ADR-0010).
- Music is decoded ahead on a worker thread into a ring buffer; the target of an upcoming transition is read ahead too.
- Short sounds (sound effects, stingers) are decoded fully into memory.
- Files at another sample rate are resampled once at load, never while playing.

### Acceptance criteria

- [ ] `cargo test`: a streamed render matches a fully preloaded render sample for sample.
- [ ] `cargo test`: a file at another sample rate plays at the right pitch and length.

### Dependencies

- REQ-CORE-001

## REQ-CORE-005: Engine output

| Item | Value |
|------|-------|
| ID | REQ-CORE-005 |
| Priority | Must |
| Status | Draft |

### Description

- A pull interface: the host calls "fill this buffer" from its own audio callback (ADR-0002).

### Acceptance criteria

- [ ] The offline render command (REQ-TOOL-001) produces its output through this interface.

### Dependencies

- REQ-CORE-001

## REQ-CORE-006: Device output

| Item | Value |
|------|-------|
| ID | REQ-CORE-006 |
| Priority | Must |
| Status | Draft |

### Description

- cuewerk can play straight to the OS audio device, bypassing the engine (ADR-0002).
- It reports the output latency.

### Acceptance criteria

- [ ] On macOS and Windows, `cuewerk play` (REQ-TOOL-002) sounds through the device and shows the output latency.
- [ ] On Linux, the device backend builds and its tests pass in CI (see limitations).

### Dependencies

- REQ-CORE-001

## REQ-CORE-007: Calibration helper

| Item | Value |
|------|-------|
| ID | REQ-CORE-007 |
| Priority | Should |
| Status | Draft |

### Description

- A function that turns tap times against a click into an offset (median error), like rhythema's `BeatClock.calibration_offset`.

### Acceptance criteria

- [ ] `cargo test`: gives the same result as rhythema's `calibration_offset` for the same taps.

### Dependencies

- None

