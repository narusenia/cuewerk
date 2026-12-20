# ADR-0019: Cue templates with roles

- Status: Accepted
- Date: 2026-12-20

## Context

A game has several songs of one kind, such as battle themes, that the game drives the same way: the same states, parameters and stingers. Each song is a cue, so these definitions were written again in every cue. The songs differ in their structure: their sections and parts are not the same in number or name, so shared definitions cannot name parts and sections directly (REQ-MUSIC-008).

## Decision

- A top-level `template` holds what the songs share: states, parameters, stingers, `bus=` and `meter=`. A cue uses one template (`use=`); a template may use one other template.
- Parts and sections carry roles (`role=`, several for a part); shared definitions and game calls name roles as `@role`.
- A cue's own definition replaces a template's of the same name.
- A part role may be absent from a song; a section role must be present exactly once, so a state never silently fails to move.
- Rejected: shared names that every song must use (ties how songs are made); skipping names a song lacks (typos go unnoticed); several templates per cue (where a definition comes from is harder to see; inheritance covers layering); templates that also share sections and parts (the songs differ there).

## Consequences

- Game code can be the same for every song of a kind, through states, parameters and `@role` calls.
- Names starting with `@` cannot be used for parts or sections.
- Loading resolves templates into plain cues, so the engine and the audio thread do not change; name checks, pickers and hot reload must follow templates.
