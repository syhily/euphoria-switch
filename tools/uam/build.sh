#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
ROOT="$ROOT" sh "$ROOT/tools/libc-bootstrap.sh"

OUT=$(mktemp -d)
cargo run --locked --release --quiet -p yu-shader --features compiler --bin dksh -- \
  "$OUT" "$ROOT/crates/yu-render/src/wgpu/shaders"

SHADERS="$ROOT/switch/shaders"
rm -f "$SHADERS"/*.dksh "$SHADERS/manifest.tsv"
cp "$OUT"/*.dksh "$OUT/manifest.tsv" "$SHADERS/"
rm -rf "$OUT"
printf '%s\n' "$SHADERS"
