# Known limitations

Gaps accepted from the start. Each entry names where it would be fixed.

## Heard-time accuracy with engine-fed output (REQ-CORE-002)

- Heard time depends on the output latency the engine reports; compared against direct device output in v0.4.

## Ducking threshold (REQ-CORE-003)

- No pass threshold in dB is set for ducking; decided by ear when the first Godot game switches over (v0.6).

## Linux (REQ-CORE-006, REQ-BIND-001)

- Linux is only built and tested in CI (GitHub Actions, offline renders). Nobody checks that it actually sounds through a device; fixed if a Linux machine becomes available.

## Engine parity (REQ-BIND-005)

- Both bindings call the same Rust engine and match sample for sample in one build. Builds for different targets (e.g. a phone) may differ by floating-point rounding; not checked.

## Shipping format (REQ-DATA-005)

- `.cwp` packs (ADR-0016) have no integrity check: a damaged pack fails to load or decodes noise.
- `key` encryption only raises the effort: the key is inside the game.


## Editor UI library (REQ-TOOL-004)

- Rune, GPUI or egui: not decided; decided in v0.7.

## Transition segments (REQ-MUSIC-007)

- No dedicated bridge segments; added when a song needs one.

## Positional sound (REQ-AMB-005)

- Pan and distance only: no elevation, occlusion or Doppler; added when needed.

## Ambience (REQ-AMB-004)

- One-shots snap only to the beat of the cue they are written in (`scatter ... at=` inside a `cue`); an `ambience` has no beat and cannot follow a playing cue's. Added if a game needs ambience tied to another cue's tempo.
- Scatter files and pitched sound variations must be held in memory (10 seconds or less, or another sample rate); longer files are refused at load.

## Effects (REQ-CORE-003)

- `delay` time is in milliseconds; a bus does not know the tempo of the music on it, so there is no beat-synced delay. Moving the time from a parameter jumps (a click while echoes sound).
- A project parameter moves the first effect of a kind on a bus; a second `peak` on the same bus cannot be moved separately.

## v0.1 shortcuts (marked `shortcut:` in the code)

- At most 32 players play at once without allocating on the audio thread (REQ-CORE-001); raise the capacity when a game needs more. Also capped: 64 sound effects at once (more are dropped), 16 stingers and 32 scatter one-shots per player.
- Events are dropped when the game has not polled 4096 of them (REQ-CORE-002); the bindings poll every frame from v0.2.
- Files at another sample rate are resampled at load and kept in memory instead of streamed (REQ-CORE-004); stream them if memory becomes a problem.
- Streamed files need a frame count in their header; WAV, FLAC and Ogg Vorbis have one (REQ-CORE-004).
- In the offline operations file, `bar:` and `beat:` times assume no seek before them (REQ-TOOL-001).
- The check against a real song needs `CUEWERK_SONG` (a KDL file whose first cue has sections `intro`, `loop` and `outro` and no params, gains or effects) and is skipped by default (`cargo test --release -- --ignored`).

## Godot exported games (REQ-BIND-001)

- cuewerk reads plain files, so in an exported game the project or pack must sit outside the `.pck`. Reading through Godot's file access is added when a game needs it.

## Godot first import (REQ-BIND-001)

- With gdext 0.5.6, Godot 4.7 and 4.8 crash on exit from the first headless import of a project without `.godot/` whenever the extension registers any class (checked with a single empty class). Later imports and play are fine; `mise run godot-test` retries the import. Fixed upstream in gdext or Godot; nothing to change in cuewerk.

## Unity package (REQ-BIND-003)

- Built libraries are not in git: install a release (`...cuewerk.git#upm/vX.Y.Z`, ADR-0017), which has every library and its import settings. Working on the package itself, `mise run unity-plugin` builds the macOS library into `unity/Plugins`.
- The release job (upm branch, tag, GitHub Release with the Unity package and the `cuewerk` command, universal on macOS) has not run yet; the package it assembles was checked by installing it as a tarball.
- Unity reports no output latency; it is estimated from the DSP buffer size. Measured per device in v0.4.
- On Android, StreamingAssets are not plain files, so `LoadProject` cannot read them by path yet. To be decided with the release pack format: reading from the APK through the AssetManager behind a pluggable file source, without copying.

## Device output and the clock (REQ-CORE-006, REQ-CORE-002)

- On Windows, shared mode runs in 10 ms periods on every output of the test PC (Realtek, NVIDIA HDMI, a Yamaha USB interface), even through IAudioClient3: about 31 ms of output latency. Exclusive mode (REQ-CORE-008, ADR-0015) runs in 3 ms periods there, 6 ms of reported latency; ASIO is not supported.
- When another application holds the device in exclusive mode, neither mode can open it; the error says so. Falling back from a refused exclusive mode to shared mode was tried off Windows only; on Windows it applies when exclusive mode is disabled in the device settings, which is not tried.
- The output latency is what the backend reports (cpal's playback timestamp), not a loopback measurement. On a Pixel 6 a PlaySound call reached the phone's own microphone in about 46 ms through device output (ADR-0013); the true latency through Unity's mixer on Android is not isolated.
- The heard-time clock follows the render lead (ADR-0014): within 0.5 ms on macOS and on a Pixel 6 in every path, but Godot's headless dummy driver still gives rms 20 ms (it plays no sound).
- Device output on Android defaults to 192 frames, measured only on a Pixel 6.

## Hot reload (REQ-DATA-003)

- Changes are found by file modification times, looked at every 0.25 s; a save that keeps the same time and size is missed.
- Unchanged files are reused by path, modification time and size, so a file replaced by one with the same time and size is not read again either.

## Scene objects (REQ-BIND-001, REQ-BIND-003)

- Speakers and listeners are 3D only; a 2D game uses the engine calls with `z = 0`.
- A zone is a sphere around the listener's position; other shapes and occlusion are game code.
- Name pickers read the project's KDL, not a `.cwp`, and in Unity only the project of the first `CuewerkAudio` in the open scene.
