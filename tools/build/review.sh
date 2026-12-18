#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
YU_TRANSLATE="$ROOT/target/fast/yu-translate"

if [ ! -x "$YU_TRANSLATE" ] || [ -n "$(find "$ROOT/crates/yu-translate" "$ROOT/Cargo.lock" -newer "$YU_TRANSLATE" -type f -print -quit 2>/dev/null)" ]; then
  (cd "$ROOT" && cargo build --locked --profile fast -p yu-translate)
fi

cd "$ROOT"
exec "$YU_TRANSLATE" review "$@"
