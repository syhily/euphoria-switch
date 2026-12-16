#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/engine/env.sh"
cd "$ROOT/engine"

TITLE_ID=05E0F0A100000000
TOOLS=${DEVKITPRO:-/opt/devkitpro}/tools/bin
DIST="$ROOT/dist"
BUILD="$ROOT/target/nsp"
ELF="$ROOT/target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf"

cargo run --release --quiet --manifest-path "$ROOT/switch/tools/dksh/Cargo.toml" -- \
  "$ROOT/target/dksh" "$ROOT/engine/crates/yu-render/src/wgpu/shaders"

unset YU_AOT_RS
case "${EUPHORIA_AOT:-auto}" in
  auto) if [ -f "$ROOT/game/pac/bn.ypf" ]; then AOT=1; else AOT=0; fi ;;
  0|1) AOT=$EUPHORIA_AOT ;;
  *) printf 'EUPHORIA_AOT must be auto, 0, or 1.\n' >&2; exit 2 ;;
esac
if [ "$AOT" = 1 ]; then
  cargo run --locked --quiet -p yu-rt --example yu-aot -- "$ROOT/game" "$ROOT/target/yu-native.rs"
  export YU_AOT_RS="$ROOT/target/yu-native.rs"
fi
cargo build -p yu-host-switch --bin euphoria-switch --release --no-default-features $BUILD_STD "$@"
unset YU_AOT_RS
mkdir -p "$DIST"
"$TOOLS/nacptool" --create "euphoria HDリマスター" "CLOCKUP" "2.0.0" "$DIST/euphoria-switch.nacp" --titleid="$TITLE_ID"

KEYSET=${SWITCH_KEYSET:-"$HOME/.switch/prod.keys"}
if [ ! -r "$KEYSET" ]; then
  printf 'Missing NSP packaging keys. Set SWITCH_KEYSET to prod.keys exported from your console.\n' >&2
  exit 2
fi

rm -rf "$BUILD"
mkdir -p "$BUILD/exefs" "$BUILD/control" "$BUILD/nca" "$BUILD/temp" "$BUILD/backup"
"$TOOLS/elf2nso" "$ELF" "$BUILD/exefs/main"
"$TOOLS/npdmtool" "$ROOT/switch/application.json" "$BUILD/exefs/main.npdm"
cp "$DIST/euphoria-switch.nacp" "$BUILD/control/control.nacp"
cp "$ROOT/switch/icon.jpg" "$BUILD/control/icon_AmericanEnglish.dat"

BUNDLE=${EUPHORIA_BUNDLE_GAME:-auto}
case "$BUNDLE" in
  auto)
    if [ -d "$ROOT/game/pac" ]; then BUNDLE=1; else BUNDLE=0; fi
    ;;
  0|1) ;;
  *)
    printf 'EUPHORIA_BUNDLE_GAME must be auto, 0, or 1.\n' >&2
    exit 2
    ;;
esac

ROMFS="$BUILD/romfs"
mkdir -p "$ROMFS/licenses" "$ROMFS/shaders" "$ROMFS/game"
cp "$ROOT/target/dksh/manifest.tsv" "$ROMFS/shaders/manifest.tsv"
cp "$ROOT/target/dksh/"*.dksh "$ROMFS/shaders/"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$ROMFS/licenses/"
cp -a "$ROOT/switch/assets/licenses/." "$ROMFS/licenses/"

if [ -d "$ROOT/switch/assets/ysbin" ]; then
  mkdir -p "$ROMFS/game/ysbin"
  rsync -a "$ROOT/switch/assets/ysbin/" "$ROMFS/game/ysbin/"
fi
if [ -d "$ROOT/switch/assets/subtitles" ]; then
  mkdir -p "$ROMFS/game/subtitles"
  rsync -a --exclude='.DS_Store' "$ROOT/switch/assets/subtitles/" "$ROMFS/game/subtitles/"
fi
if [ -d "$ROOT/switch/assets/resources" ]; then
  mkdir -p "$ROMFS/game/resources"
  rsync -a --exclude='.DS_Store' "$ROOT/switch/assets/resources/" "$ROMFS/game/resources/"
fi
cargo run -q -p yu-translate --bin pack-translation -- \
  --input "$ROOT/switch/assets/translate" \
  --output "$ROMFS/game/translate.json"
cp "$ROOT/switch/assets/sjis_ext.bin" "$ROMFS/game/sjis_ext.bin"

set -- -k "$KEYSET" --nologo --keygeneration=1 \
  --titleid="$TITLE_ID" \
  --nspdir="$DIST" --ncadir="$BUILD/nca" --tempdir="$BUILD/temp" --backupdir="$BUILD/backup" \
  --exefsdir="$BUILD/exefs" --controldir="$BUILD/control" --romfsdir="$ROMFS"

if [ "$BUNDLE" = 1 ]; then
  if [ ! -d "$ROOT/game/pac" ]; then
    printf 'EUPHORIA_BUNDLE_GAME=1 requires a local game/pac directory.\n' >&2
    exit 2
  fi
  mkdir -p "$ROMFS/game/pac"
  rsync -a --exclude='.DS_Store' --exclude='*.bak' "$ROOT/game/pac/" "$ROMFS/game/pac/"
  for name in yscfg.dat yssfs.dat; do
    if [ -f "$ROOT/game/$name" ]; then cp "$ROOT/game/$name" "$ROMFS/game/$name"; fi
  done
fi

hacbrewpack "$@"
NSP_ID=$(printf '%s' "$TITLE_ID" | tr 'A-F' 'a-f')
mv "$DIST/$NSP_ID.nsp" "$DIST/euphoria-switch.nsp"
printf '%s\n' "$DIST/euphoria-switch.nsp"
