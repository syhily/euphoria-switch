#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SRC="$ROOT/reverse/wine/src"
OUT="${YURIS_WINE_BIN_DIR:-$ROOT/reverse/.work/wine-bin}"
mkdir -p "$OUT"

CFLAGS="-O1 -Wall -Wextra -Wno-unused-parameter -fno-strict-aliasing"
LDFLAGS="-Wl,--image-base=0x20000000"

i686-w64-mingw32-gcc $CFLAGS -shared "$SRC/worker.c" "$SRC/runner_lib.c" "$SRC/abi.S" -o "$OUT/wine_worker.dll"
i686-w64-mingw32-gcc $CFLAGS $LDFLAGS "$SRC/launcher.c" -o "$OUT/wine_launcher.exe"
i686-w64-mingw32-gcc -O2 -Wall -Werror -Wl,--image-base=0x20000000 "$ROOT/reverse/wine/smoke.c" -o "$OUT/smoke32.exe"

echo "built worker/launcher into $OUT"
