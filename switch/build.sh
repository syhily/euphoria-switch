#!/bin/sh
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/switch/env.sh"
cd "$ROOT"
cargo build -p yu-host-switch --bin euphoria-switch --release --no-default-features $BUILD_STD "$@"
T=/opt/devkitpro/tools/bin
mkdir -p "$ROOT/dist"
$T/nacptool --create "euphoria" "syhily" "0.1.0" "$ROOT/dist/euphoria-switch.nacp"
$T/elf2nro "$ROOT/target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf" "$ROOT/dist/euphoria-switch.nro" --nacp="$ROOT/dist/euphoria-switch.nacp"
echo "$ROOT/dist/euphoria-switch.nro"
