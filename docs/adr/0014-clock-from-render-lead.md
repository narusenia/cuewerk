# ADR-0014: The clock follows the render lead

- Status: Accepted
- Date: 2026-12-20

## Context

ADR-0009 interpolated heard time from the last render. Drivers that render several blocks at once and then wait (Unity on Android, Godot's headless driver) made that clock jump: on a Pixel 6 through Unity it was off by rms 5 ms, up to 17 ms.

## Decision

- The audio thread tracks the lead: the OS time of a render minus the audio time of its first frame. Each 0.25 s block keeps its largest lead (its latest-timed render, such as the first of a burst); the estimate is the lower median of the last 8 blocks and the current one.
- Mixer time is the OS clock minus that estimate, capped at what has been rendered and never going back.
- Rejected: interpolating from the last render (jumps with bursts); a decaying maximum (one late render shifts the clock for a long time, and the decay itself drifts the clock).

## Consequences

- Through Unity on a Pixel 6 the clock stays within 0.5 ms (rms 0.09 ms); on macOS every path stays within 0.4 ms.
- For about the first 0.25 s after the engine starts, and for about a second after a glitch, the clock settles.
- Godot's headless dummy driver still gives an uneven clock (rms 20 ms); it plays no sound, so this only affects the headless test's clock figure.
