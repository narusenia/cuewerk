# Roadmap

| Stage | Content | Done when |
|---|---|---|
| v0.1 Core and offline | REQ-CORE-001, 002, 004, 005, 007; REQ-MUSIC-001–006; REQ-DATA-001, 002; REQ-TOOL-001 | `cargo test` passes, and rendering rhythema's `static_skyline_128` rewritten in KDL with REQ-TOOL-001 joins intro, loop and outro without gaps |
| v0.2 Godot | REQ-CORE-003; REQ-BIND-001 (engine-fed output only) | A Godot 4.8 test scene plays a cue, receives beat signals, and ducking works |
| v0.3 rhythema | REQ-BIND-002 | rhythema's `mise run test` and `mise run sync-test` pass, and the one-frame outro delay is gone |
| v0.4 Development loop and ambience | REQ-DATA-003, 004; REQ-TOOL-003; REQ-AMB-001–004 | Saving KDL while rhythema runs changes what is heard; `cuewerk check` and constant generation work; rhythema's field ambience plays through cuewerk |
| v0.5 Device output | REQ-CORE-006; REQ-TOOL-002; REQ-AMB-005; output selection in REQ-BIND-001 | `cuewerk play` sounds on macOS and Windows (Linux builds and tests in CI), and Godot can choose direct output |
| v0.6 Unity | REQ-BIND-003, 004, 005 | Rhythma plays through cuewerk, builds for Android and iOS, and the Android latency comparison is recorded |
| v0.7 Editor | REQ-TOOL-004; REQ-DATA-006 | An edit saved in the editor reaches the running game and the KDL diff contains only the changed values |
| Later | REQ-DATA-005; REQ-MUSIC-007 | — |

## Notes

- v0.2 is done (2026-12-20) except choosing direct device output from Godot, which comes with v0.5.
- v0.1 is done (2026-12-20). REQ-MUSIC-006 is implemented; its criterion is checked with rhythema in v0.3 (REQ-BIND-002).
- Gaps accepted for each stage are listed in [limitations.md](limitations.md).
- v0.3 and the field ambience in v0.4 include work in the rhythema repository.
