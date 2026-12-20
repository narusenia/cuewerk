# 11. Shipping

In development the game reads the KDL file and the WAV/FLAC files as they are, and reloads them when they are saved. For a release, pack them into one compressed file.

## Hot reload

While the game runs, saving the KDL file or any sound file it uses reloads the project. Playing cues switch to the new content where they are:

- the same section (by name) at the same place in it; if the section became shorter, it ends now
- parts on or off and parameter values as they were
- scheduled changes, ducking, playing stingers, crossfades and one-shots carry over

Files that did not change are not decoded again. A save that breaks the project (a typo, a missing file) keeps the old content playing and reports why: Godot's `reloaded` signal, Unity's `OnReloaded` event, and a warning in the log.

| Where | Switch | Default |
|---|---|---|
| Godot | `hot_reload` | on in debug builds |
| Unity | `hotReload` | on; works only in development builds and the editor |
| `cuewerk play` | always on | |

Files are looked at every 0.25 seconds by their modification time and size. A cue the new project no longer has plays on unchanged; a new cue can be played after the reload.

## Packs

`cuewerk pack` puts the KDL file and every file it uses into one `.cwp` file, with audio compressed:

```sh
cuewerk pack audio/project.kdl -o build/audio.cwp
```

The game loads the pack instead of the KDL, with the same calls and names:

```gdscript
cw.load_project("res://audio.cwp")
```

```csharp
cw.LoadProject(Path.Combine(Application.streamingAssetsPath, "audio.cwp"));
```

| Codec | Use |
|---|---|
| `vorbis` (default) | Ogg Vorbis at `--quality` (-0.2 to 1, default 0.6). Small; the choice for most games. |
| `flac` | Lossless, 24-bit. Larger than Vorbis. |

Files are decoded when the game loads the pack, as in development (long files stream).

### Encryption

| `--encrypt` | Protects against | Key |
|---|---|---|
| `none` (default) | nothing: anyone can unpack it with cuewerk | none |
| `light` | casual browsing of the game's files | built into cuewerk; the game needs nothing |
| `key` | tools that know cuewerk's built-in key | your own 32-byte key; the game must set it before loading |

```sh
openssl rand -hex 32 > audio.key        # once; keep it out of version control
cuewerk pack audio/project.kdl -o build/audio.cwp --encrypt key --key-file audio.key
```

```gdscript
cw.set_pack_key(key_bytes)   # PackedByteArray of 32 bytes
cw.load_project("res://audio.cwp")
```

```csharp
cw.SetPackKey(keyBytes);     // byte[32]
cw.LoadProject(path);
```

Encryption raises the effort needed to rip the audio; it cannot prevent it, because the key ships inside the game. Packs carry no checksum: a damaged pack fails to load or plays noise.

## Unity package

Each release is published as a git tag `upm/vX.Y.Z` holding the ready package, with native libraries for every platform and their import settings:

```json
"com.cuewerk.cuewerk": "https://github.com/narusenia/cuewerk.git#upm/v0.5.0"
```

The same package is attached to the [GitHub release](https://github.com/narusenia/cuewerk/releases) as a `.tgz` for offline installs (Package Manager, "Install package from tarball"). To change version, edit the tag in `manifest.json`.

## Godot extension

Build the extension for each target platform (`cargo build -p cuewerk-godot --release`) and list the libraries in the `.gdextension` file. cuewerk reads plain files, so in an exported game the KDL or pack and the sound files must sit outside the `.pck` (next to the executable, for example).

## Checklist

1. `cuewerk check` passes, and the name constants are regenerated.
2. `cuewerk pack` builds the pack; listen to it once with the game.
3. The game loads the pack (and sets the key, for `--encrypt key`).
4. Hot reload is off in the release build (it is by default).
