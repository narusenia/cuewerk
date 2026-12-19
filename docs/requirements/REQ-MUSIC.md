# MUSIC requirements (interactive music)

## REQ-MUSIC-001: Sections

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-001 |
| Priority | Must |
| Status | Draft |

### Description

- A cue holds several sections (horizontal arrangement) (ADR-0008).
- A switch happens at one of: immediately, next beat, next bar, every N bars, end of section.
- A crossfade length can be given.

### Acceptance criteria

- [ ] `cargo test`: for each of the five timings, the switch lands on the expected sample.

### Dependencies

- REQ-CORE-001

## REQ-MUSIC-002: Gapless intro, loop and outro

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-002 |
| Priority | Must |
| Status | Draft |

### Description

- rhythema's intro → loop → outro (ADR-0018 in rhythema) can be written with sections.

### Acceptance criteria

- [ ] `cargo test`: an offline render shows no gap and no overlap at the joins.

### Dependencies

- REQ-MUSIC-001

## REQ-MUSIC-003: Parts

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-003 |
| Priority | Must |
| Status | Draft |

### Description

- Parts play in sync and are layered in and out (vertical arrangement).
- Each state names the parts that sound; `set_state` switches them, with a timing and a fade length.

### Acceptance criteria

- [ ] `cargo test`: a part's volume starts to change at the head of the specified bar.

### Dependencies

- REQ-MUSIC-001

## REQ-MUSIC-004: Parameters

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-004 |
| Priority | Must |
| Status | Draft |

### Description

- Values from 0 to 1, mapped through linear or piecewise-linear curves to part volume or low-pass cutoff.

### Acceptance criteria

- [ ] `cargo test`: after `set_param`, the mapped value follows the curve.

### Dependencies

- REQ-MUSIC-003, REQ-CORE-003

## REQ-MUSIC-005: Stingers

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-005 |
| Priority | Must |
| Status | Draft |

### Description

- Short phrases layered over the music, aligned to a beat or bar head (what rhythema's `BeatSound` does today).

### Acceptance criteria

- [ ] `cargo test`: a stinger starts exactly on the sample of the target beat.

### Dependencies

- REQ-CORE-001

## REQ-MUSIC-006: Direct calls from code

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-006 |
| Priority | Must |
| Status | Draft |

### Description

- The game can drive the music without data rules, with operations matching `at_bar`, `set_part`, `play_outro` and `duck` (ADR-0005).

### Acceptance criteria

- [ ] Everything rhythema's `Conductor` does today can be done through these calls (checked by REQ-BIND-002).

### Dependencies

- REQ-MUSIC-001, REQ-MUSIC-003, REQ-CORE-003

## REQ-MUSIC-007: Transition segments

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-007 |
| Priority | Could |
| Status | Draft |

### Description

- A dedicated bridge segment played between two sections. Not built now (ADR-0008).

### Acceptance criteria

- [ ] `cargo test`: a switch through a transition segment lands each join on the expected sample.

### Dependencies

- REQ-MUSIC-001

