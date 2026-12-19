# ADR-0013: Unity on Android plays straight to the device by default

- Status: Accepted
- Date: 2026-12-20

## Context

REQ-BIND-004 asks how the two outputs compare on Android. Measured on a Pixel 6 (Android 15) with Unity 6000.7.1:

| Path | Output latency | Heard-time clock vs OS clock | PlaySound call to the phone's microphone |
|------|----------------|------------------------------|-------------------------------------------|
| Unity's mixer (`OnAudioFilterRead`), default DSP buffer | 85 ms (Unity's buffers only) | rms 0.09 ms, max 0.5 ms (ADR-0014) | not isolated |
| Device output (AAudio low-latency, 192 frames) | 12.8 ms (reported) | rms 0.29 ms, max 1.0 ms | median 46 ms |

- Unity opens its output at 24 kHz with a session id, which keeps AAudio out of its low-latency (MMAP) path: its buffer is 8192 frames (about 340 ms), and it renders in bursts.
- The microphone figure includes the input latency. While Unity's `Microphone` records, Unity's own output seems to move to the earpiece, so the Unity path's figure could not be taken the same way.
- Device output reached low latency only once cpal's `realtime` feature asked AAudio for low-latency mode.

## Decision

- `CuewerkAudio.output` is `Auto`, `Engine` or `Device`; `Auto` plays straight to the device on Android and through the AudioSource elsewhere.
- On Android, device output defaults to 192 frames a callback.
- cpal's `realtime` feature is on: a real-time audio thread, and AAudio's low-latency mode.
- Rejected: keeping Unity's mixer on Android (latency and burst rendering unfit for rhythm games).

## Consequences

- On Android, cuewerk's sound bypasses Unity's AudioMixer and Unity's audio focus handling.
- 192 frames suits a Pixel 6 (48-frame bursts); other devices are not measured yet.
