# MUSIC requirements (interactive music)

## REQ-MUSIC-001: Sections

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-001 |
| Priority | Must |
| Status | Done |

### Description

- A cue holds several sections (horizontal arrangement) (ADR-0008).
- A switch happens at one of: immediately, next beat, next bar, every N bars, end of section.
- A crossfade length can be given.

### Acceptance criteria

- [x] `cargo test`: for each of the five timings, the switch lands on the expected sample.

### Dependencies

- REQ-CORE-001

## REQ-MUSIC-002: Gapless intro, loop and outro

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-002 |
| Priority | Must |
| Status | Done |

### Description

- An intro → loop → outro song, with the outro starting on an allowed bar, can be written with sections.

### Acceptance criteria

- [x] `cargo test`: an offline render shows no gap and no overlap at the joins.

### Dependencies

- REQ-MUSIC-001

## REQ-MUSIC-003: Parts

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-003 |
| Priority | Must |
| Status | Done |

### Description

- Parts play in sync and are layered in and out (vertical arrangement).
- Each state names the parts that sound; `set_state` switches them, with a timing and a fade length.

### Acceptance criteria

- [x] `cargo test`: a part's volume starts to change at the head of the specified bar.

### Dependencies

- REQ-MUSIC-001

## REQ-MUSIC-004: Parameters

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-004 |
| Priority | Must |
| Status | Done |

### Description

- Values from 0 to 1, mapped through linear or piecewise-linear curves to part volume or low-pass cutoff.

### Acceptance criteria

- [x] `cargo test`: after `set_param`, the mapped value follows the curve.

### Dependencies

- REQ-MUSIC-003, REQ-CORE-003

## REQ-MUSIC-005: Stingers

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-005 |
| Priority | Must |
| Status | Done |

### Description

- Short phrases layered over the music, aligned to a beat or bar head.

### Acceptance criteria

- [x] `cargo test`: a stinger starts exactly on the sample of the target beat.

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

- [ ] Everything the first Godot game's music clock does today can be done through these calls (checked by REQ-BIND-002).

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


## REQ-MUSIC-008: Cue templates and roles

| Item | Value |
|------|-------|
| ID | REQ-MUSIC-008 |
| Priority | Should |
| Status | Draft |

### Description

- Songs of one kind (every battle theme, say) share their states, parameters and stingers, while each song keeps its own sections and parts (ADR-0019).
- A top-level `template` holds states, parameters, stingers, `bus=` and `meter=`. A cue takes one with `use=`; `bpm=` stays per cue. A template may `use=` one other template; the nearer definition wins, and a cycle is a load error.
- A definition in the cue with the same name as one from its template replaces it; other names are added to that cue only.
- Parts and sections take `role=`; a part may have several roles, comma-separated. Templates and cues name them as `@role`.
- A part role may match no part in a song (nothing changes there). A section role must match exactly one section in each song that uses it; none or several is a load error.
- Game code can name roles too: `set_part(player, "@rhythm", ...)` affects every part with that role, `go(player, "@climax")` moves to that section. Names starting with `@` are roles.
- Name constants (`cuewerk check`), editor name pickers and hot reload include names that come from templates; saving a template reloads every cue that uses it.

### Acceptance criteria

- [ ] `cargo test`: two cues with different parts use one template; a state and a parameter from it act on each cue's parts by role, and a cue's own state of the same name replaces the template's.
- [ ] `cargo test`: a template that uses another resolves the nearer definition first; a cycle, a missing section role and a doubled section role are load errors naming the template or cue.
- [ ] `cargo test`: `set_part` and `go` with `@role` act on the matching parts and section.
- [ ] `cuewerk check` emits constants for states and parameters that come from templates, under each cue.

### Dependencies

- REQ-MUSIC-001, REQ-MUSIC-003, REQ-MUSIC-004, REQ-MUSIC-005, REQ-MUSIC-006, REQ-DATA-004
