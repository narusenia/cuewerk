# Roadmap

| Stage | Content | Done when |
|---|---|---|
| v0.1 Core and offline | REQ-CORE-001, 002, 004, 005, 007; REQ-MUSIC-001–006; REQ-DATA-001, 002; REQ-TOOL-001 | `cargo test` passes, and a real intro/loop/outro song rewritten in KDL renders with gapless joins through REQ-TOOL-001 |
| v0.2 Godot | REQ-CORE-003; REQ-BIND-001 (engine-fed output only) | A Godot 4.8 test scene plays a cue, receives beat signals, and ducking works |
| v0.3 Unity | REQ-BIND-003, 005 (engine-fed output) | A Unity 6000.7 project plays a cue through the UPM package and receives beat events, and Godot and Unity render the same audio |
| v0.4 Device output | REQ-CORE-006, 008; REQ-TOOL-002; REQ-AMB-005; output selection in REQ-BIND-001 | `cuewerk play` sounds on macOS and Windows (Linux builds and tests in CI), Godot and Unity can choose direct output, and Windows can play in exclusive mode |
| v0.5 Development loop and ambience | REQ-DATA-003, 004; REQ-TOOL-003; REQ-AMB-001–004 | Saving KDL while a game runs changes what is heard; `cuewerk check` and constant generation work; a game's field ambience plays through cuewerk |
| v0.6 Replace a Godot game's music code | REQ-BIND-002 | The first Godot game's own tests pass on cuewerk, and the one-frame outro delay of its current code is gone |
| v0.7 Editor | REQ-TOOL-004; REQ-DATA-006 | An edit saved in the editor reaches the running game and the KDL diff contains only the changed values |
| Later | REQ-MUSIC-007; REQ-BIND-004 (mobile: iOS on a device, Android file access) | — |

## Notes

- Gaps accepted for each stage are listed in [limitations.md](limitations.md).
- v0.1 is done (2026-12-20). REQ-MUSIC-006 is implemented; its criterion is checked in v0.6 (REQ-BIND-002).
- 2026-12-20: the first Unity game targets PC, so mobile (REQ-BIND-004) moved to Later; Android was already measured on a Pixel 6 (ADR-0013).
- v0.5 (2026-12-20): done in cuewerk: hot reload (`cuewerk play`, Godot, Unity; scheduled changes carry over, unchanged files are reused), `cuewerk check` with GDScript and C# constants, and ambience (`ambience` node with beds, scatters and states; beat-snapped scatters in cues, ADR-0011). Left: playing a game's field ambience through cuewerk, in the game repository.
- 2026-12-20, beyond the plan: more bus effects (high-pass, shelf and peak EQ, delay, distortion, bitcrush, chorus, flanger) movable by parameters, sound variations (several files by order, drawn gain and pitch), moving positioned sounds, and the user reference in [docs/reference](../reference/README.md).
- REQ-MUSIC-008 (cue templates and roles, ADR-0019) was agreed on 2026-12-20 and is not yet placed in a stage.
- Release numbers count API changes and are not the stages above: release 0.6.0 (2026-12-20) carries the scene objects below, while stage v0.6 is still open.
- 2026-12-20, beyond the plan: scene objects (ADR-0018): cue, speaker, listener and zone nodes and components, player objects that wait for bars, an engine instance made on first use, looping sounds with `stop_sound`, and editor name pickers.
- 2026-12-20: REQ-DATA-005 (release packs, ADR-0016) and Unity package releases (ADR-0017) are done ahead of plan.
- v0.4 in progress (2026-12-20): device output, `cuewerk play` and `latency`, device output from Godot and Unity, positional sound, and CI builds of the Unity libraries are done; Android measured on a Pixel 6 (device output by default there, ADR-0013; clock follows the render lead, ADR-0014); Windows checked: shared mode about 31 ms, exclusive mode 6 ms (ADR-0015), and Unity plays to the device by default there.
- v0.3 is done (2026-12-20): a Unity 6000.7.1 PlayMode test plays a cue, receives beat events and ducks.
- v0.2 is done (2026-12-20) except choosing direct device output from Godot, which comes with v0.4.
- Unity comes before replacing the Godot game's music code (reordered 2026-12-20): Unity is the engine in use from here on.
- v0.6 and the field ambience in v0.5 include work in the game repositories.
