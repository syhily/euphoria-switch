#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$SCRIPT_DIR/../.." && pwd)
SWITCH_DIR="$ROOT/switch"
source "$SCRIPT_DIR/version.sh"

log() { printf '[build-switch] %s\n' "$*"; }
die() { printf '[build-switch] error: %s\n' "$*" >&2; exit 1; }

resolve_bundle() {
    local bundle=${EUPHORIA_BUNDLE_GAME:-auto}
    case "$bundle" in
        auto) if [[ -d "$ROOT/game/pac" ]]; then bundle=1; else bundle=0; fi ;;
        0|1) ;;
        *) die "EUPHORIA_BUNDLE_GAME must be auto, 0, or 1." ;;
    esac
    printf '%s' "$bundle"
}

BUNDLE=$(resolve_bundle)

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
        -e "EUPHORIA_BUNDLE_GAME=$BUNDLE" \
        -e "EUPHORIA_AOT=${EUPHORIA_AOT:-auto}" \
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
if [[ "$BUNDLE" = "1" ]]; then
    NSP_FILE="$DIST/Euphoria.HD-${APP_VERSION}-Switch.nsp"
else
    NSP_FILE="$DIST/Euphoria.HD-${APP_VERSION}-Switch-headless.nsp"
fi

mkdir -p "$DIST"

unset YU_AOT_RS
export YU_DKSH_DIR="$ROOT/target/switch-gpu-shaders"
UAM="${UAM:-$TOOLS/uam}" cargo run --manifest-path "$ROOT/Cargo.toml" --locked -p yu-render \
    --features backend-wgpu --bin shader-dksh -- "$YU_DKSH_DIR"
cargo run --manifest-path "$ROOT/Cargo.toml" --locked -p yu-render \
    --features shader-plan --bin shader-plan --quiet -- --verify "$YU_DKSH_DIR" --target dksh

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
YUSUB_FILE="$STAGE_TRANSLATE/translate.yusub"
if [[ -f "$ROOT/game/pac/bn.ypf" ]]; then
    rm -f "$YUSUB_FILE"
    cargo run --manifest-path "$ROOT/Cargo.toml" --locked --release --quiet -p yu-translate --bin yu-yusub -- \
        "$ROOT/game" "$ROOT/localization/translate" "$YUSUB_FILE"
    export YU_YUSUB="$YUSUB_FILE"
else
    unset YU_YUSUB
fi

GLYPH_SHEET_FILE="$STAGE_TRANSLATE/glyph-sheet.yugs"
MISANS_SUBSET_FILE="$STAGE_TRANSLATE/misans-subset.ttf"
GLYPH_SHEET_ARGS=(--subset-source "$ROOT/localization/fonts/MiSans.ttf" --subset-font "$MISANS_SUBSET_FILE")
for font in OPPOSans MiSans OPPOSerif; do
    GLYPH_SHEET_ARGS+=(--font "$ROOT/localization/fonts/$font.ttf" --watch "$ROOT/localization/fonts/$font.ttf")
done
if [[ -n "${EUPHORIA_GLYPH_SHEET_STYLES:-}" ]]; then
    GLYPH_SHEET_ARGS+=(--styles "$EUPHORIA_GLYPH_SHEET_STYLES")
fi
if [[ -f "$ROOT/game/pac/bn.ypf" && "${EUPHORIA_GLYPH_SHEET:-1}" != "0" ]]; then
    cargo run --manifest-path "$ROOT/Cargo.toml" --locked --release --quiet -p yu-translate --bin yu-glyph-sheet -- \
        "$ROOT/game" "$GLYPH_SHEET_FILE" "$ROOT/localization/translate" "${GLYPH_SHEET_ARGS[@]}" \
        --subtitles "$ROOT/localization/subtitles" \
        --watch "$ROOT/game" --watch "$ROOT/localization/translate" --watch "$ROOT/localization/subtitles"
fi

if [[ -f "$MISANS_SUBSET_FILE" ]]; then
    export YU_FONT_FILE="$MISANS_SUBSET_FILE"
fi
cargo build --manifest-path "$SWITCH_DIR/Cargo.toml" --locked -p euphoria-switch --bin euphoria-switch --release $BUILD_STD "$@"
unset YU_FONT_FILE
unset YU_AOT_RS
unset YU_YUSUB
"$TOOLS/nacptool" --create "Euphoria HD" "CLOCKUP" "$APP_VERSION" "$NACPP_FILE" --titleid="$TITLE_ID"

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

ROMFS="$BUILD/romfs"
mkdir -p "$ROMFS/licenses" "$ROMFS/game"
if [[ -f "$GLYPH_SHEET_FILE" && "${EUPHORIA_GLYPH_SHEET:-1}" != "0" ]]; then
    mkdir -p "$ROMFS/fonts"
    cp "$GLYPH_SHEET_FILE" "$ROMFS/fonts/glyph-sheet.yugs"
fi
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
