#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
YU_TRANSLATE="$ROOT/target/debug/yu-translate"

if [ ! -x "$YU_TRANSLATE" ]; then
  cd "$ROOT/engine"
  cargo build --locked -p yu-translate
fi

cd "$ROOT"
exec "$YU_TRANSLATE" review "$@"
