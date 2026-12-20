# 9. Unity

The Unity binding is a UPM package, `com.cuewerk.cuewerk`, with the `Cuewerk.CuewerkAudio` component and the scene components of [Scene objects](12-scene-objects.md). It is tested with Unity 6000.7.

## Setup

1. Add the package to `Packages/manifest.json` (see [Shipping](11-shipping.md#unity-package) for versions):

   ```json
   "com.cuewerk.cuewerk": "https://github.com/narusenia/cuewerk.git#upm/v0.7.0"
   ```

2. Put a `CuewerkAudio` component on a GameObject with an `AudioSource`.
3. Load a project by absolute path, then play. Or set `projectFile` and use `CuewerkAudio.Instance` or the [scene components](12-scene-objects.md); with no `CuewerkAudio` in the scene, one is made when first used.

```csharp
using Cuewerk;
using UnityEngine;

public class Music : MonoBehaviour
{
    CuewerkAudio cw;

    void Start()
    {
        cw = GetComponent<CuewerkAudio>();
        if (!cw.LoadProject(System.IO.Path.Combine(Application.streamingAssetsPath, "audio/project.kdl"))) return;
        int id = cw.Play("battle");
        cw.OnBeat += (player, beat, time) => Debug.Log($"beat {beat} heard at {time}");
        cw.SetState(id, "calm");
    }
}
```

Use [name constants](10-cli.md#check) instead of string literals: `cw.Play(Names.Battle.Name)`.

## Fields

Read in `Awake`; set them in the Inspector or before the GameObject becomes active.

| Field | Default | Meaning |
|---|---|---|
| `projectFile` | "" | A project to load in `Awake`; a relative path is under StreamingAssets. |
| `output` | `Auto` | `Engine`: through the AudioSource and Unity's mixer. `Device`: straight to the OS default output device. `Auto`: Device on Windows and Android, where Unity's own output was measured at about 85 ms with an uneven clock; Engine elsewhere. |
| `bufferFrames` | 0 | Frames per device callback with device output; 0 picks 192 on Android and the OS default elsewhere. |
| `exclusiveMode` | false | With device output on Windows, take the device alone (WASAPI exclusive mode): about 6 ms instead of about 31 ms, while other applications are silenced. Falls back to shared mode when refused. Best offered to players as a setting. |
| `hotReload` | true | Reload the project when its files are saved ([hot reload](11-shipping.md#hot-reload)). Works only in development builds and the editor. |

## Methods

Methods that take a player use the id from `Play`. Methods returning `bool` return false and log the reason as an error on failure (an unknown name, for instance). Timing strings are `""`, `"now"`, `"beat"`, `"bar"`, `"end"` or `"every 4"` ([timings](01-concepts.md#timings)).

### Project

| Method | Does |
|---|---|
| `bool LoadProject(string path)` | Loads a KDL or `.cwp` by absolute path and switches buses and sounds to it. |
| `void SetPackKey(byte[] key)` | The key for packs encrypted with a key: 32 bytes, or null to clear. Call before `LoadProject`. |
| `static CuewerkAudio Instance` | The component in use, made on a new GameObject if there is none. |

### Players

| Method | Does |
|---|---|
| `int Play(string cue)` | Starts a cue or ambience. Returns the player id, or -1. |
| `CuewerkPlayer PlayCue(string cue)` | Starts a cue or ambience and returns a [player object](12-scene-objects.md#player-objects), or null. |
| `bool Stop(int player)` | Stops at once. |
| `bool SetState(int player, string state)` | Switches to a [state](03-music.md#states). |
| `bool SetParam(int player, string param, float value)` | Sets a cue or ambience [parameter](03-music.md#parameters). |
| `bool Go(int player, string section, string timing = "", double fadeBeats = 0)` | Moves to a section; `""` uses the section's `exit=`. |
| `bool GoAfter(int player, string section, long earliestBar, string timing = "")` | Moves at the first allowed boundary at or after a bar. |
| `bool SetPart(int player, string part, bool on, double fadeBeats = 0, string timing = "")` | Fades a part in or out; `""` means now. |
| `bool Stinger(int player, string stinger, string timing = "")` | Plays a stinger; `""` means now. |
| `bool Duck(int player, float db, double holdBeats, double releaseBeats, string timing = "")` | Ducks the cue; `""` means now. |
| `bool AtBar(int player, long bar, long token)` | Raises `OnDue` with `token` at the head of the bar. |
| `bool Seek(int player, double secs)` | Jumps to a song time along the default path. |

### Sounds and mix

| Method | Does |
|---|---|
| `int PlaySound(string sound)` | Plays a [sound](04-sounds.md). Returns an id for `StopSound`, or -1. |
| `bool StopSound(int id, double fadeSecs = 0.05)` | Stops a playing sound, fading out. |
| `int PlaySoundAt(string sound, Vector3 position)` | Plays a sound at a position. Returns an id for `MoveSound` and `StopSound`, or -1. |
| `bool MoveSound(int id, Vector3 position)` | Moves a playing positioned sound. |
| `void SetListener(Vector3 position, Vector3 right)` | Where the listener is and which way is its right, e.g. `SetListener(cam.position, cam.right)`. |
| `bool SetProjectParam(string param, float value)` | Sets a [project parameter](02-project-file.md#project-parameters). |
| `bool SetBusVolume(string bus, float db)` | A bus volume in dB, on top of its `volume=`. |
| `float[] Spectrum(string bus, int count, float lowHz, float highHz)` | Band levels of a bus with a `spectrum` effect. |

### Clock

| Member | Does |
|---|---|
| `double HeardTime` | Seconds of audio heard now. |
| `double SongTime(int player)` | Song seconds of a player as heard now; -1 before its first event. |
| `double OutputLatency` | The output latency being taken off. |
| `void SetOffset(double secs)` | The player's calibration offset. |
| `static double CalibrationOffset(double[] taps, double clickBpm)` | The offset that cancels the median tap error. |

See [Clock and events](07-clock-and-events.md).

## Events

Raised on the main thread, in `Update`, when the event is heard.

| Event | Arguments |
|---|---|
| `OnBeat` | `Action<int, long, double>`: player, beat, time |
| `OnBar` | `Action<int, long, double>`: player, bar, time |
| `OnSection` | `Action<int, string, double>`: player, section, time |
| `OnMarker` | `Action<int, string, double>`: player, marker, time |
| `OnScheduled` | `Action<int, string, long>`: player, section, bar |
| `OnDue` | `Action<int, long, double>`: player, token, time |
| `OnEnded` | `Action<int>`: player |
| `OnReloaded` | `Action<string>`: null when it worked, else the error |
| `OnSoundEnded` | `Action<int>`: sound id |

## Platforms

The package carries native libraries for macOS, Windows (x64), Linux (x64), Android (arm64, armv7, x86_64) and iOS. On Android, files in StreamingAssets are not plain files yet, so `LoadProject` cannot read them by path ([limitations](../implementation/limitations.md#unity-package-req-bind-003)).

## Testing

`mise run unity-test` runs the PlayMode tests in a throwaway project (set `UNITY` to the editor binary if it is not in the default place).
