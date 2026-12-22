#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$SCRIPT_DIR/../.." && pwd)
SWITCH_DIR="$ROOT/switch"
source "$SCRIPT_DIR/version.sh"

log() { printf '[build-switch] %s\n' "$*"; }
die() { printf '[build-switch] error: %s\n' "$*" >&2; exit 1; }

if [[ "${1:-}" != "--in-container" ]]; then
    KEYSET=${SWITCH_KEYSET:-"$ROOT/prod.keys"}
    if [[ ! -r "$KEYSET" ]]; then
        KEYSET="$HOME/.switch/prod.keys"
    fi
    [[ -r "$KEYSET" ]] || die "Missing NSP packaging keys. Set SWITCH_KEYSET to prod.keys exported from your console."
    docker build -t euphoria-switch-devkit "$SCRIPT_DIR"
    docker run --rm --user "$(id -u):$(id -g)" \
        -e CARGO_HOME=/work/target/cargo-home \
        -e SWITCH_KEYSET=/run/euphoria-switch/prod.keys \
        -e "EUPHORIA_BUNDLE_GAME=${EUPHORIA_BUNDLE_GAME:-auto}" \
        -e "EUPHORIA_AOT=${EUPHORIA_AOT:-auto}" \
        -e "EUPHORIA_YUSUB=${EUPHORIA_YUSUB:-auto}" \
        -v "$KEYSET:/run/euphoria-switch/prod.keys:ro" \
        -v "$ROOT:/work" \
        -w /work \
        euphoria-switch-devkit ./tools/build/build-switch.sh --in-container "$@"
    exit 0
fi
shift

export ROOT
if [[ ! -f "$SWITCH_DIR/Cargo.lock" ]]; then
    cargo generate-lockfile --manifest-path "$SWITCH_DIR/Cargo.toml"
fi
. "$SCRIPT_DIR/env-switch.sh"

BUILD="$ROOT/target/nsp"
DIST="$ROOT/dist/switch"
ELF="$ROOT/target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf"
TOOLS=${DEVKITPRO:-/opt/devkitpro}/tools/bin
TITLE_ID=05E0F0A100000000
NACPP_FILE="$DIST/euphoria-switch.nacp"
NSP_FILE="$DIST/euphoria-switch-${APP_VERSION}.nsp"

mkdir -p "$DIST"

cargo run --manifest-path "$ROOT/Cargo.toml" --locked --release --quiet -p yu-render --features backend-wgpu --bin shader-dksh-check -- \
    "$SWITCH_DIR/shaders"

unset YU_AOT_RS
AOT=${EUPHORIA_AOT:-auto}
case "$AOT" in
    auto) if [[ -f "$ROOT/game/pac/bn.ypf" ]]; then AOT=1; else AOT=0; fi ;;
    0|1) ;;
    *) die "EUPHORIA_AOT must be auto, 0, or 1." ;;
esac
if [[ "$AOT" = "1" ]]; then
    cargo run --manifest-path "$ROOT/Cargo.toml" --locked --quiet -p yu-vm --bin yu-aot -- "$ROOT/game" "$ROOT/target/yu-native.rs"
    export YU_AOT_RS="$ROOT/target/yu-native.rs"
fi

STAGE_TRANSLATE="$ROOT/target/switch-translate"
mkdir -p "$STAGE_TRANSLATE"
TRANSLATE_JSON="$STAGE_TRANSLATE/translate.json"
cargo run --manifest-path "$ROOT/Cargo.toml" --locked -q -p yu-translate --bin pack-translation -- \
    --input "$ROOT/localization/translate" \
    --output "$TRANSLATE_JSON"

YUSUB=${EUPHORIA_YUSUB:-auto}
case "$YUSUB" in
    auto) if [[ -f "$ROOT/game/pac/bn.ypf" ]]; then YUSUB=1; else YUSUB=0; fi ;;
    0|1) ;;
    *) die "EUPHORIA_YUSUB must be auto, 0, or 1." ;;
esac
unset YU_YUSUB
if [[ "$YUSUB" = "1" ]]; then
    YUSUB_FILE="$STAGE_TRANSLATE/translate.yusub"
    cargo run --manifest-path "$ROOT/Cargo.toml" --locked --quiet -p yu-devtools --bin yu-yusub -- \
        "$ROOT/game" "$TRANSLATE_JSON" "$YUSUB_FILE"
    export YU_YUSUB="$YUSUB_FILE"
fi

cargo build --manifest-path "$SWITCH_DIR/Cargo.toml" --locked -p euphoria-switch --bin euphoria-switch --release $BUILD_STD "$@"
unset YU_AOT_RS
unset YU_YUSUB
"$TOOLS/nacptool" --create "euphoria HD" "CLOCKUP" "$APP_VERSION" "$NACPP_FILE" --titleid="$TITLE_ID"

KEYSET=${SWITCH_KEYSET:-"$HOME/.switch/prod.keys"}
[[ -r "$KEYSET" ]] || die "Missing NSP packaging keys. Set SWITCH_KEYSET to prod.keys exported from your console."

rm -rf "$BUILD"
mkdir -p "$BUILD/exefs" "$BUILD/control" "$BUILD/nca" "$BUILD/temp" "$BUILD/backup"
python3 - "$SWITCH_DIR/application.json" "$BUILD/application.json" "$APP_VERSION" << 'PY'
import json
import sys

src, dst, version = sys.argv[1], sys.argv[2], sys.argv[3]
parts = version.split(".")
if len(parts) != 3 or not all(p.isdigit() for p in parts):
    raise SystemExit(f"invalid version {version!r}: expected MAJOR.MINOR.PATCH")
major, minor, patch = (int(p) for p in parts)
if max(major, minor, patch) > 63:
    raise SystemExit(f"version components must fit in 6 bits: {version!r}")
npdm_version = (major << 26) | (minor << 20) | (patch << 16)
with open(src, encoding="utf-8") as f:
    data = json.load(f)
data["version"] = hex(npdm_version)
with open(dst, "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2)
    f.write("\n")
PY
log "staged NPDM with version ${APP_VERSION} in $BUILD"
"$TOOLS/elf2nso" "$ELF" "$BUILD/exefs/main"
"$TOOLS/npdmtool" "$BUILD/application.json" "$BUILD/exefs/main.npdm"
cp "$NACPP_FILE" "$BUILD/control/control.nacp"
cp "$ROOT/localization/icon.jpg" "$BUILD/control/icon_AmericanEnglish.dat"

BUNDLE=${EUPHORIA_BUNDLE_GAME:-auto}
case "$BUNDLE" in
    auto) if [[ -d "$ROOT/game/pac" ]]; then BUNDLE=1; else BUNDLE=0; fi ;;
    0|1) ;;
    *) die "EUPHORIA_BUNDLE_GAME must be auto, 0, or 1." ;;
esac

ROMFS="$BUILD/romfs"
mkdir -p "$ROMFS/licenses" "$ROMFS/shaders" "$ROMFS/game"
cp "$SWITCH_DIR/shaders/manifest.tsv" "$ROMFS/shaders/manifest.tsv"
cp "$SWITCH_DIR/shaders/"*.dksh "$ROMFS/shaders/"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$ROMFS/licenses/"
cp -a "$ROOT/licenses/." "$ROMFS/licenses/"

if [[ -d "$SWITCH_DIR/ysbin" ]]; then
    mkdir -p "$ROMFS/game/ysbin"
    rsync -a "$SWITCH_DIR/ysbin/" "$ROMFS/game/ysbin/"
fi
if [[ -d "$ROOT/localization/subtitles" ]]; then
    mkdir -p "$ROMFS/game/subtitles"
    rsync -a --exclude='.DS_Store' "$ROOT/localization/subtitles/" "$ROMFS/game/subtitles/"
fi
if [[ -d "$ROOT/localization/assets" ]]; then
    mkdir -p "$ROMFS/game/resources"
    rsync -a --exclude='.DS_Store' "$ROOT/localization/assets/" "$ROMFS/game/resources/"
fi
if [[ "$YUSUB" != "1" ]]; then
    cp "$TRANSLATE_JSON" "$ROMFS/game/translate.json"
fi

args=(
    -k "$KEYSET" --nologo --keygeneration=1
    --titleid="$TITLE_ID"
    --nspdir="$BUILD/out" --ncadir="$BUILD/nca" --tempdir="$BUILD/temp" --backupdir="$BUILD/backup"
    --exefsdir="$BUILD/exefs" --controldir="$BUILD/control" --romfsdir="$ROMFS"
)

if [[ "$BUNDLE" = "1" ]]; then
    [[ -d "$ROOT/game/pac" ]] || die "EUPHORIA_BUNDLE_GAME=1 requires a local game/pac directory."
    mkdir -p "$ROMFS/game/pac"
    rsync -a --exclude='.DS_Store' --exclude='*.bak' "$ROOT/game/pac/" "$ROMFS/game/pac/"
    for name in yscfg.dat yssfs.dat; do
        if [[ -f "$ROOT/game/$name" ]]; then cp "$ROOT/game/$name" "$ROMFS/game/$name"; fi
    done
fi

mkdir -p "$BUILD/out"
hacbrewpack "${args[@]}"
NSP_ID=$(printf '%s' "$TITLE_ID" | tr 'A-F' 'a-f')
mv "$BUILD/out/$NSP_ID.nsp" "$NSP_FILE"
log "done: $NSP_FILE"
