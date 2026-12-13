#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
YU_TRANSLATE="$ROOT/target/fast/yu-translate"

# The optimized binary is built once: when it is missing, or when the tool's own sources are
# newer than it. A launch never compiles otherwise.
if [ ! -x "$YU_TRANSLATE" ] || [ -n "$(find "$ROOT/engine/crates/yu-translate" "$ROOT/engine/Cargo.lock" -newer "$YU_TRANSLATE" -type f -print -quit 2>/dev/null)" ]; then
  (cd "$ROOT/engine" && cargo build --locked --profile fast -p yu-translate)
fi

cd "$ROOT"
exec "$YU_TRANSLATE" review "$@"
