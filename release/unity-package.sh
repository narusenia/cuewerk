#!/usr/bin/env bash
# Assembles the Unity package with native libraries (ADR-0017).
# usage: release/unity-package.sh <plugins dir laid out like unity/Plugins> <out dir>
# The out dir gets the package files at its root, as the upm branch holds them.
set -euo pipefail
plugins=$1
out=$2
root=$(cd "$(dirname "$0")/.." && pwd)

version=$(sed -n 's/^ *"version": *"\(.*\)".*/\1/p' "$root/unity/package.json")
for manifest in Cargo.toml ffi/Cargo.toml godot/Cargo.toml; do
  v=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/$manifest" | head -1)
  [ "$v" = "$version" ] || { echo "$manifest is $v, unity/package.json is $version" >&2; exit 1; }
done
if [ -n "${RELEASE_TAG:-}" ] && [ "$RELEASE_TAG" != "v$version" ]; then
  echo "tag $RELEASE_TAG does not match version $version" >&2
  exit 1
fi

rm -rf "$out"
mkdir -p "$out"
cp -R "$root/unity/." "$out/"
rm -f "$out/.gitignore"
# Libraries and the import settings Unity cannot write into an installed package.
cp -R "$plugins/." "$out/Plugins/"
cp -R "$root/release/unity-plugins/." "$out/Plugins/"
# The license files, with metas, at the package root.
cp "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$out/"
cp -R "$root/release/unity-root/." "$out/"
# Every file needs its meta in an installed package; a meta without its file means a library is missing.
missing=0
while IFS= read -r meta; do
  [ -e "${meta%.meta}" ] || { echo "missing ${meta%.meta}" >&2; missing=1; }
done < <(find "$out" -name '*.meta')
while IFS= read -r f; do
  [ -e "$f.meta" ] || { echo "no meta for $f" >&2; missing=1; }
done < <(find "$out" -mindepth 1 ! -name '*.meta')
[ "$missing" = 0 ] || exit 1
echo "$version"
