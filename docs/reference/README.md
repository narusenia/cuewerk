# cuewerk reference

How to describe music, sound effects and ambience for cuewerk, and how to drive them from a game.

New to cuewerk? Read [Concepts](01-concepts.md) first, then the chapter for your engine ([Godot](08-godot.md) or [Unity](09-unity.md)) and [Music](03-music.md).

| Chapter | What it covers |
|---|---|
| [1. Concepts](01-concepts.md) | Projects, cues, sections, parts, states, parameters, buses, and the units cuewerk counts in |
| [2. Project files](02-project-file.md) | The KDL file: its header, paths, project parameters, and how errors are reported |
| [3. Music](03-music.md) | `cue`: sections, parts, markers, states, parameters, stingers, beat-snapped one-shots, timings, curves, templates and roles |
| [4. Sound effects](04-sounds.md) | `sound`: variations with random gain and pitch, positioned sounds and the listener |
| [5. Ambience](05-ambience.md) | `ambience`: looping beds, random one-shots, states and parameters |
| [6. Buses and effects](06-buses-and-effects.md) | `bus`: routing, and every effect with its properties and the values parameters can move |
| [7. Clock and events](07-clock-and-events.md) | Heard time, song time, beat and bar events, calibration |
| [8. Godot](08-godot.md) | The `Cuewerk` node: properties, methods, signals |
| [9. Unity](09-unity.md) | The `CuewerkAudio` component: fields, methods, events |
| [10. Command line](10-cli.md) | `cuewerk render`, `play`, `latency`, `check`, `pack`, and the operations file |
| [11. Shipping](11-shipping.md) | `.cwp` packs, encryption keys, installing the Unity package, hot reload in development |
| [12. Scene objects](12-scene-objects.md) | Cue, speaker, listener and zone nodes and components, player objects, name pickers |

Known gaps are listed in [limitations](../implementation/limitations.md); the reasons behind the design are in the [ADRs](../adr/).
