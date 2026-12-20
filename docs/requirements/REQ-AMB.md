# AMB requirements (ambience)

## REQ-AMB-001: Looping beds

| Item | Value |
|------|-------|
| ID | REQ-AMB-001 |
| Priority | Must |
| Status | Done |

### Description

- Continuous ambience (rain, crowd, air conditioning) that loops without a seam (ADR-0011).

### Acceptance criteria

- [x] `cargo test`: an offline render shows no gap and no overlap at the loop point.

### Dependencies

- REQ-CORE-004

## REQ-AMB-002: Randomized one-shots

| Item | Value |
|------|-------|
| ID | REQ-AMB-002 |
| Priority | Must |
| Status | Done |

### Description

- Picks from a set of sounds and plays them with interval, volume, pitch and pan drawn from ranges in the data.
- A fixed random seed reproduces the same result (for tests and replays).

### Acceptance criteria

- [x] `cargo test`: intervals and volumes stay within the given ranges.
- [x] `cargo test`: the same seed renders the same output.

### Dependencies

- REQ-CORE-004

## REQ-AMB-003: State and parameter crossfades

| Item | Value |
|------|-------|
| ID | REQ-AMB-003 |
| Priority | Must |
| Status | Done |

### Description

- `set_state` crossfades to another ambience; `set_param` changes volume or low-pass, with the same mechanism as REQ-MUSIC-003 and REQ-MUSIC-004.

### Acceptance criteria

- [x] `cargo test`: a state change crossfades over the given length.

### Dependencies

- REQ-MUSIC-003, REQ-MUSIC-004

## REQ-AMB-004: Beat-aligned one-shots

| Item | Value |
|------|-------|
| ID | REQ-AMB-004 |
| Priority | Should |
| Status | Done |

### Description

- Randomized one-shots can be snapped to the beats or bars of a given cue: a `scatter` with `at=` inside that cue.

### Acceptance criteria

- [x] `cargo test`: a snapped one-shot starts exactly on the beat's sample.

### Dependencies

- REQ-AMB-002, REQ-CORE-002

## REQ-AMB-005: Panning and distance attenuation

| Item | Value |
|------|-------|
| ID | REQ-AMB-005 |
| Priority | Should |
| Status | Done |

### Description

- Given source and listener positions, a sound is panned left/right and attenuated by distance. Nothing more (ADR-0011).

### Acceptance criteria

- [x] `cargo test`: volume follows the distance curve and pan follows the side.

### Dependencies

- REQ-CORE-003

