# ADR-0017: Unity package releases on an upm branch and GitHub Releases

- Status: Accepted
- Date: 2026-12-20

## Context

Built native libraries are not in git, so the package installed from a git URL has none (REQ-BIND-003). CI already builds them for every platform. The repository is public; the license is MIT OR Apache-2.0.

## Decision

- Pushing a tag `vX.Y.Z` runs a release job: it builds every native library, puts them into a copy of `unity/`, commits that to the `upm` branch, tags it `upm/vX.Y.Z`, and attaches the same package as a `.tgz` to a GitHub Release.
- A game installs it by git URL: `https://github.com/narusenia/cuewerk.git#upm/vX.Y.Z`.
- The job fails unless the tag, `unity/package.json` and the Rust crates have the same version.
- Rejected: committing libraries to `main` (binaries in every clone); tarballs only (updating by hand); OpenUPM for now (can be added on the same branch later).

## Consequences

- The `upm` branch history holds every released binary.
- The `cuewerk` command is attached to the release too, for packing on the build machine.
