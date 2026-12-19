# Known limitations

Gaps accepted from the start. Each entry names where it would be fixed.

## Heard-time accuracy with engine-fed output (REQ-CORE-002)

- Heard time depends on the output latency the engine reports; compared against direct device output in v0.5.

## Ducking threshold (REQ-CORE-003)

- No pass threshold in dB is set for ducking; decided by ear when rhythema switches over (v0.3).

## Linux (REQ-CORE-006, REQ-BIND-001)

- Linux is only built and tested in CI (GitHub Actions, offline renders). Nobody checks that it actually sounds through a device; fixed if a Linux machine becomes available.

## Engine parity (REQ-BIND-005)

- Floating-point differences between builds may keep Godot and Unity from matching sample for sample; checked in v0.6, where a tolerance is set if needed.

## Shipping format (REQ-DATA-005)

- The release packing and compression format is not decided; decided before a demo ships.

## Unity engine output (REQ-BIND-003)

- `OnAudioFilterRead` or a native audio plugin: not decided; decided in v0.6.

## Editor UI library (REQ-TOOL-004)

- Rune, GPUI or egui: not decided; decided in v0.7.

## Transition segments (REQ-MUSIC-007)

- No dedicated bridge segments; added when a song needs one.

## Positional sound (REQ-AMB-005)

- Pan and distance only: no elevation, occlusion or Doppler; added when needed.
