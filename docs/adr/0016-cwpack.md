# ADR-0016: cwpack, one file of KDL and Vorbis or FLAC, with optional encryption

- Status: Accepted
- Date: 2026-12-20

## Context

Development reads KDL and WAV/FLAC straight from folders (ADR-0006). A release wants fewer, smaller files that are not plain audio. A 75 s stereo part is about 13 MB as 16-bit WAV (ADR-0010).

## Decision

- `cuewerk pack <file.kdl> -o <file.cwpack>` writes one file: the KDL text as written, and every file it names, by the path the KDL gives. `load_project` opens a `.cwpack` like a KDL file, through the same parser and loader.
- Audio is Ogg Vorbis by default (`--quality`), FLAC with `--codec flac`. Decoding drops the encoder delay and padding, so lengths and loop points stay sample-exact.
- Encryption has three levels: `none`; `light`, AES-256-CTR with a key built into cuewerk (stops casual extraction, not a determined one); `key`, AES-256-CTR with a 32-byte key the game passes in (`set_pack_key`). CTR keeps any byte range readable on its own, so streaming seeks as before.
- Rejected: zip (more code to read entries from it than our index, and no encryption); Opus (no decoder in symphonia); a compiled binary form of the KDL (one more format to keep in step).

## Consequences

- Encoding Vorbis builds libvorbis (C) into the `cuewerk` command; the game-side libraries only decode, in Rust.
- A pack has no integrity check: a damaged or wrongly keyed pack fails to load or decodes noise.
- A key built into the game can be found by whoever looks for it; `key` only raises the effort.
