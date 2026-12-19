# ADR-0006: Text sources, no build in development, hot reload

- Status: Accepted
- Date: 2026-12-20

## Context

The aim is to remove CRIWARE's friction: binary project and output files (ACB/AWB) that git cannot diff or merge, a build and reimport after every change, weak live editing, and names in code drifting from names in data.

## Decision

- Source data is text, diffable in git.
- In development the runtime reads the sources and WAV/FLAC directly; a build happens only for release.
- Saving a source reloads it in the running game.
- Name mismatches are caught by a check command, generated constants and errors in development.
- Rejected: building binary banks on every change.

## Consequences

- The runtime must parse sources and handle reloads safely while playing (REQ-DATA-003).
- A separate packing step is needed for release (REQ-DATA-005).
