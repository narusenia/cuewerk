# ADR-0012: Feed Unity through OnAudioFilterRead

- Status: Accepted
- Date: 2026-12-20

## Context

The Unity binding needs an engine-fed output (ADR-0002): Unity must call cuewerk's render from its audio thread. Unity offers two ways: the `OnAudioFilterRead` callback of a MonoBehaviour, and native audio plugins (the Native Audio Plugin SDK) that run as AudioMixer effects.

## Decision

- A MonoBehaviour's `OnAudioFilterRead` calls the Rust render through P/Invoke, passing the pinned sample array without allocating.
- cuewerk renders stereo; with more output channels the others are silent, with one channel left and right are averaged.
- Rejected: a native audio plugin (more code for the effect definition and parameters, and static linking plus registration on iOS, for no latency gain: both run per DSP buffer, and lower latency comes from direct device output in v0.4).

## Consequences

- C# code runs on the audio thread and must not allocate there.
- cuewerk's mix reaches Unity as one stereo stream on an AudioSource, which can still be routed to an AudioMixer group.
