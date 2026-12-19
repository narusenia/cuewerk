# cuewerk — agent guide

Interactive music middleware for games, written in Rust, used from Godot and Unity.

## Where things are

- Requirements: `docs/requirements/` (`REQ-{SCOPE}-{SEQ}`; start at `overview.md`)
- Plan: `docs/implementation/roadmap.md`; accepted gaps: `docs/implementation/limitations.md`
- Decisions: `docs/adr/`
- Session handoffs: `docs/handoff/handoff_YYYY-MM-DD.md` (never at the repository root)
- Agent rules: `.agents/rules/` (`.claude/` only holds symlinks into `.agents/`)
- First users: rhythema (Godot, `~/ghq/tangled.org/narusenia.tngl.sh/rhythema`) and Rhythma (Unity, `~/UnityProjects/Rhythma`)

## Rules

- **Tools and tasks**: mise pins the toolchain (Rust 1.100.1; Godot 4.8 from v0.2). Common operations are mise tasks (`mise run test`, `mise run render`, ...); they are set up in v0.1.
- **Git**: work directly on `main`. Commits are one-line English Conventional Commits with concrete names (e.g. `feat: add kdl cue parser`), never stage numbers. Push only when the user asks. Remote: `git@github.com:narusenia/cuewerk.git`.
- **Edit `.agents/`**, not `.claude/`: `.claude/` only holds symlinks.
- **Audio thread**: follow `.agents/rules/realtime-audio.md`.
- **Language**: docs, README, code, comments and commit messages are in English. Talk with the user in Japanese.
- **Docs consistency**: when finishing a piece of work, check whether it affects the requirements, ADRs or roadmap under `docs/`, and if it does, ask the user whether to update them.
