# 12. Scene objects

Nodes (Godot) and components (Unity) that play audio from the scene, so most games need no audio code. They all use one engine instance, made on first use.

| Godot node | Unity component | Does |
|---|---|---|
| `CuewerkCue` | `CuewerkCue` | Plays a cue or ambience while it is in the scene. |
| `CuewerkSpeaker3D` | `CuewerkSpeaker` | Plays a [sound](04-sounds.md) at its position and follows it as it moves. |
| `CuewerkListener3D` | `CuewerkListener` | Hears positioned sounds; put it on the camera or the player. |
| `CuewerkZone3D` | `CuewerkZone` | Drives a `CuewerkCue` by how close the listener is. |

In the editor, speakers, listeners and zones show their icon in the 3D view (Unity: the Scene view), and a selected zone shows its radius and blend distance as spheres.

To add one in Unity, use **GameObject > Cuewerk** (also in the Hierarchy's right-click menu), which makes a GameObject with the component under the selected object, or **Add Component > Cuewerk** on an existing one. In Godot, add the node from the Create New Node dialog.

## The engine instance

Scene objects use the first `Cuewerk` node or `CuewerkAudio` component in the scene, or make one when there is none. The one they make is kept across scene changes.

| | Where the project is named |
|---|---|
| Godot | Project setting `cuewerk/project`, or the node's `project_file` property. A node made on demand loads the setting. |
| Unity | The `projectFile` field of a `CuewerkAudio` you put in the first scene (a relative path is under StreamingAssets). One made on demand has no project until `LoadProject`; to keep yours across scenes, call `DontDestroyOnLoad` on it. |

From code: `Cuewerk.instance()` in Godot, `CuewerkAudio.Instance` in Unity.

## Player objects

`play_cue(cue)` (Godot) and `PlayCue(cue)` (Unity) return a player object instead of an id. Its methods are the player methods of the engine chapter without the player argument (`set_state`, `go`, `stinger`, `stop`, ...), and its signals or events carry no player id.

Wait for a bar:

```gdscript
var player = Cuewerk.instance().play_cue("battle")
await player.wait_bar(16)    # the head of bar 16 was heard
player.set_state("boss")
```

```csharp
var player = CuewerkAudio.Instance.PlayCue("battle");
yield return player.WaitForBar(16);   // in a coroutine
player.SetState("boss");
```

The wait goes on at once if the bar has passed, and when the player ends.

## Cue

| Property (Godot / Unity) | Default | Meaning |
|---|---|---|
| `cue` | | The cue or ambience. |
| `autoplay` / `playOnStart` | true | Play when it enters the tree (Godot) or at `Start` (Unity). |
| `start_state` / `startState` | "" | State to switch to when it starts. |

It stops when removed from the scene. `get_player()` / `Player` gives the player object for every other call; the Godot node also re-emits the player's signals.

## Speaker

| Property (Godot / Unity) | Default | Meaning |
|---|---|---|
| `sound` | | The project sound. Give it `loop=#true` for a sound that keeps going: an engine hum, a fire. |
| `autoplay` / `playOnStart` | false | Play when it enters the tree or at `Start`. |
| `fade_out` / `fadeOut` | 0.05 | Seconds to fade out over when stopped or removed. |

`play()` / `Play()` plays the sound (on top of any still playing) and `stop()` / `Stop()` stops them all. `finished` / `OnFinished` fires when every sound it played has ended.

## Listener

Sets the listener from its position and its right vector every frame. Use one.

## Zone

A sphere around the zone's position.

| Property (Godot / Unity) | Default | Meaning |
|---|---|---|
| `target` | | The `CuewerkCue` to drive (a node path in Godot). |
| `param` | "" | A parameter of the cue set from 1 within `radius` to 0 at `radius + blend`, in a straight line. |
| `radius` | 5 | |
| `blend` | 5 | |
| `enter_state` / `enterState` | "" | State when the listener comes inside `radius`. |
| `exit_state` / `exitState` | "" | State when it leaves. |

## Name pickers

In the editor, name properties (cue, sound, state, parameter) offer the names in the project as a list, read from its KDL file (Godot: the project setting `cuewerk/project`; Unity: the `projectFile` of the first `CuewerkAudio` in the scene); other text can still be typed. Names inside a cue are listed once the cue is set. In Unity, mark your own string fields the same way:

```csharp
[CuewerkName("sound")] public string hitSound;
[CuewerkName("state", Scope = "cue")] public string state;   // states of the cue named in field `cue`
```
