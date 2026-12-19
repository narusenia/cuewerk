# ADR-0015: Windows exclusive mode through our own WASAPI code; Unity plays to the device on Windows

- Status: Accepted
- Date: 2026-12-20

## Context

The first Unity game targets PC. Measured on a Windows 11 PC (i5-12400; Realtek, NVIDIA HDMI and a Yamaha USB interface):

| Path | Output latency | Heard-time clock vs OS clock |
|------|----------------|------------------------------|
| Unity's mixer (`OnAudioFilterRead`) | 85 ms (Unity's buffers only) | rms 1.1 ms, max 5.2 ms |
| Device output, shared mode (cpal) | 32 ms | rms 0.2 ms, max 0.75 ms |
| Device output, exclusive mode | 6.0 ms (3 ms periods) | under 0.01 ms |

- Shared mode runs in 10 ms periods on every output of that PC, also through IAudioClient3's low-latency shared streams; exclusive mode allows 3 ms.
- cpal opens WASAPI in shared mode only.

## Decision

- Device output on Windows can ask for exclusive mode: our own event-driven WASAPI code (the `windows` crate), trying 32-bit float, 24-bit and 16-bit samples, on a "Pro Audio" thread. If the device refuses, it falls back to cpal's shared mode.
- Exclusive mode is an option for the game to offer its players (`--exclusive`, Unity `exclusiveMode`, Godot `device_exclusive`), off by default: it holds other applications' sound off.
- Unity's `Auto` output plays straight to the device on Windows as well as Android (ADR-0013).
- Rejected: ASIO (needs the ASIO SDK and LLVM to build, and only helps players with audio interfaces); IAudioClient3 (no gain on the measured drivers).

## Consequences

- On Windows, cuewerk's sound bypasses Unity's AudioMixer by default.
- The 6 ms is the reported latency, not a loopback measurement.
