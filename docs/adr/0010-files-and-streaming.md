# ADR-0010: WAV and FLAC sources, streamed music, compression decided later

- Status: Accepted
- Date: 2026-12-20

## Context

A 40-bar loop at 128 BPM is about 75 s; one stereo 16-bit 44.1 kHz part is about 13 MB. Songs have several parts.

## Decision

- Sources are WAV and FLAC.
- Music is decoded ahead on a worker thread into a ring buffer, including the target of a coming switch. Short sounds are decoded fully into memory.
- Sample-rate conversion happens once at load.
- The shipping compression is chosen with the release build; decoders are pluggable until then.
- Rejected: everything in memory; fixing a compressed format now.

## Consequences

- Streaming must stay sample-exact with preloaded playback (REQ-CORE-004).
