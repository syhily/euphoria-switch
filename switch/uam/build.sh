#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"

OUT=$(mktemp -d)
cargo run --manifest-path "$ROOT/Cargo.toml" --locked --release --quiet -p yu-render --features shader-compiler --bin shader-dksh -- "$OUT"

SHADERS="$ROOT/switch/shaders"
rm -f "$SHADERS"/*.dksh "$SHADERS/manifest.tsv"
cp "$OUT"/*.dksh "$OUT/manifest.tsv" "$SHADERS/"
rm -rf "$OUT"
printf '%s\n' "$SHADERS"
