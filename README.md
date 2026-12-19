# cuewerk

Interactive music middleware for games, written in Rust.

cuewerk owns the mix and the clock. It plays music and sound effects with sample-accurate transitions, and drives sections, layers, parameters and ambience from plain-text data, so the same song behaves and sounds the same in Godot and Unity.

- **Sample-accurate music**: sections, layers and stingers switch on exact beats and bars; the game reads a smooth, latency-compensated song position and timestamped beat events.
- **Same data, every engine**: one KDL description drives Godot (GDExtension) and Unity (C#), through cuewerk's own buses and effects.
- **No build step in development**: the runtime reads KDL and WAV/FLAC directly and reloads them while the game runs.
- **Living ambience**: looping beds, randomized one-shots and state- or parameter-driven crossfades, optionally on the music's beat.

Status: design only. See [docs/requirements/overview.md](docs/requirements/overview.md) and [docs/implementation/roadmap.md](docs/implementation/roadmap.md).

Platforms: macOS, Windows, Linux; Android and iOS through Unity.
