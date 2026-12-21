#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

WIN_DIR=$(cd "$(dirname "$0")/../../windows" && pwd)
ROOT=$(cd "$WIN_DIR/.." && pwd)

TOOLCHAIN="nightly-2026-11-25"
TARGET="x86_64-pc-windows-gnu"
source "$SCRIPT_DIR/version.sh"
VERSION="$APP_VERSION"
DIST_DIR="${EUPHORIA_WINDOWS_DIST:-$ROOT/dist/windows}"
PKG_DIR="$DIST_DIR/Euphoria"
ZIP_OUT="$DIST_DIR/Euphoria-${VERSION}-Windows-x86_64.zip"

BUILD_ROOT="$ROOT/target/windows-build"
TOOLS_DIR="$BUILD_ROOT/tools"
WORKSPACE_TARGET="${CARGO_TARGET_DIR:-$ROOT/target/windows-gnu-target}"

log() { printf '[build-windows] %s\n' "$*"; }
die() { printf '[build-windows] error: %s\n' "$*" >&2; exit 1; }

for cmd in rustup cargo cmake zig python3 sips; do
    command -v "$cmd" >/dev/null 2>&1 || die "required command not found: $cmd"
done

rustup target add "$TARGET" --toolchain "$TOOLCHAIN" >/dev/null 2>&1 \
    || die "failed to install Rust target $TARGET for $TOOLCHAIN"
rustup component add rust-mingw --toolchain "$TOOLCHAIN" >/dev/null 2>&1 || true

export RUSTUP_TOOLCHAIN="$TOOLCHAIN"
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export LIBZ_SYS_STATIC=1

mkdir -p "$TOOLS_DIR"
cp "$WIN_DIR/tools/zig-cc.sh" "$TOOLS_DIR/zig-cc.sh"
cp "$WIN_DIR/tools/zig-ar.sh" "$TOOLS_DIR/zig-ar.sh"
cp "$WIN_DIR/tools/zig-ranlib.sh" "$TOOLS_DIR/zig-ranlib.sh"
cp "$WIN_DIR/tools/linker.py" "$TOOLS_DIR/linker.py"
cp "$WIN_DIR/tools/zig-dlltool.sh" "$TOOLS_DIR/dlltool"
ln -sf dlltool "$TOOLS_DIR/x86_64-w64-mingw32-dlltool"
chmod +x "$TOOLS_DIR/zig-cc.sh" "$TOOLS_DIR/zig-ar.sh" "$TOOLS_DIR/zig-ranlib.sh" "$TOOLS_DIR/linker.py" "$TOOLS_DIR/dlltool"

RES_ROOT="$ROOT/localization"

export PATH="$TOOLS_DIR:$PATH"

FT_BUILD="$BUILD_ROOT/freetype-x86_64"
if [ ! -f "$FT_BUILD/.stamp" ] || [ ! -f "$FT_BUILD/lib/libfreetype.a" ]; then
    log "locating freetype-sys sources"
    (cd "$WIN_DIR" && cargo fetch --manifest-path "$WIN_DIR/Cargo.toml" >/dev/null 2>&1 || true)
    FT_SRC=$(python3 -c '
import glob, os
m = sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/freetype-sys-0.23.*/freetype2")))
print(m[-1] if m else "")
')
    [ -n "$FT_SRC" ] && [ -f "$FT_SRC/CMakeLists.txt" ] || die "freetype-sys sources not found"
    log "building static FreeType for x86_64-windows-gnu via zig cc"
    rm -rf "$BUILD_ROOT/ft-cmake" "$FT_BUILD" "$BUILD_ROOT/ft-src"
    mkdir -p "$BUILD_ROOT/ft-src"
    cp -R "$FT_SRC/." "$BUILD_ROOT/ft-src/"
    python3 -c '
import sys
p = sys.argv[1]
s = open(p).read()
s = s.replace("  enable_language(RC)\n", "")
s = s.replace("src/base/ftver.rc)", "src/base/ftdebug.c)")
open(p, "w").write(s)
' "$BUILD_ROOT/ft-src/CMakeLists.txt"
    cmake -S "$BUILD_ROOT/ft-src" -B "$BUILD_ROOT/ft-cmake" \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_C_COMPILER="$TOOLS_DIR/zig-cc.sh" \
        -DCMAKE_SYSTEM_NAME=Windows \
        -DCMAKE_SYSTEM_PROCESSOR=AMD64 \
        -DCMAKE_AR="$TOOLS_DIR/zig-ar.sh" \
        -DCMAKE_RANLIB="$TOOLS_DIR/zig-ranlib.sh" \
        -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY \
        -DBUILD_SHARED_LIBS=OFF \
        -DFT_DISABLE_ZLIB=TRUE \
        -DFT_DISABLE_BZIP2=TRUE \
        -DFT_DISABLE_PNG=TRUE \
        -DFT_DISABLE_HARFBUZZ=TRUE \
        -DFT_DISABLE_BROTLI=TRUE \
        -DCMAKE_INSTALL_PREFIX="$FT_BUILD" >/dev/null
    cmake --build "$BUILD_ROOT/ft-cmake" -j "${CMAKE_BUILD_PARALLEL_LEVEL:-8}" >/dev/null
    cmake --install "$BUILD_ROOT/ft-cmake" >/dev/null
    [ -f "$FT_BUILD/lib/libfreetype.a" ] || die "static FreeType build failed"
    touch "$FT_BUILD/.stamp"
fi

export PKG_CONFIG_LIBDIR="$FT_BUILD/lib/pkgconfig"
export PKG_CONFIG_PATH="$FT_BUILD/lib/pkgconfig"
export PKG_CONFIG_ALLOW_CROSS=1
export CC_x86_64_pc_windows_gnu="$TOOLS_DIR/zig-cc.sh"
export AR_x86_64_pc_windows_gnu="$TOOLS_DIR/zig-ar.sh"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$TOOLS_DIR/linker.py"
export CARGO_TARGET_DIR="$WORKSPACE_TARGET"

mkdir -p "$BUILD_ROOT"
TR_JSON="$BUILD_ROOT/localization_translate.json"
if [ ! -f "$TR_JSON" ] || [ "$RES_ROOT/translate/metadata.json" -nt "$TR_JSON" ] || [ -n "$(find "$RES_ROOT/translate/scenes" -newer "$TR_JSON" -type f 2>/dev/null | head -n 1)" ]; then
    log "packing Switch translation into translate.json"
    (cd "$ROOT" && cargo run --release --quiet -p yu-translate --bin pack-translation -- \
        --input "$RES_ROOT/translate" --output "$TR_JSON")
fi

AOT="${EUPHORIA_WINDOWS_AOT:-auto}"
case "$AOT" in
    auto) if [ -f "$ROOT/game/pac/bn.ypf" ]; then AOT=1; else AOT=0; fi ;;
    0|1) ;;
esac
unset YU_AOT_RS
if [ "$AOT" = "1" ]; then
    mkdir -p "$BUILD_ROOT/aot"
    if [ ! -f "$BUILD_ROOT/aot/yu-native.rs" ] || [ "$ROOT/game/pac/bn.ypf" -nt "$BUILD_ROOT/aot/yu-native.rs" ]; then
        log "generating script AOT source"
        (cd "$ROOT" && cargo run --locked --release --quiet -p yu-vm --bin yu-aot -- \
            "$ROOT/game" "$BUILD_ROOT/aot/yu-native.rs")
    fi
    export YU_AOT_RS="$BUILD_ROOT/aot/yu-native.rs"
    log "script AOT enabled"
fi

DXIL_DIR="$BUILD_ROOT/dxil"
if [ "${EUPHORIA_WINDOWS_DXIL:-auto}" != "0" ] && command -v docker >/dev/null 2>&1; then
    DXC_DIR="$BUILD_ROOT/dxc-linux"
    if [ ! -x "$DXC_DIR/bin/dxc" ]; then
        log "downloading Microsoft DirectXShaderCompiler (Linux dxc for offline DXIL build)"
        mkdir -p "$BUILD_ROOT/dxc-download"
        curl -fL --retry 2 -o "$BUILD_ROOT/dxc-download/dxc.tar.gz" \
            "https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.10.2611/linux_dxc_2026_11_25.x86_x64.tar.gz" \
            && rm -rf "$DXC_DIR" && mkdir -p "$DXC_DIR" \
            && tar -xzf "$BUILD_ROOT/dxc-download/dxc.tar.gz" -C "$DXC_DIR" \
            || log "warning: failed to download/extract dxc; DX12 will compile shaders at runtime"
    fi
    if [ -x "$DXC_DIR/bin/dxc" ]; then
        log "generating HLSL from WGSL for offline DXIL compilation"
        (cd "$WIN_DIR/tools/dxil-pack" && \
            CARGO_TARGET_DIR="$BUILD_ROOT/dxil-pack-target" cargo run --release --quiet -- \
            "$ROOT/crates/yu-render/src/wgpu/shaders" "$DXIL_DIR" "$WIN_DIR/src/present.wgsl")
        rm -f "$DXIL_DIR"/*.dxil
        log "compiling DXIL via dxc in Docker"
        if docker run --rm --platform linux/amd64 -v "$DXIL_DIR:/work" -v "$DXC_DIR:/dxc:ro" yuris-re-wine:x11 bash -c '
set -e
cd /work
while IFS=$(printf "\t") read -r rel entry prof id; do
  [ -n "$id" ] || continue
  /dxc/bin/dxc -T "$prof" -E "$entry" -HV 2018 -no-warnings "/work/$rel" -Fo "/work/$id.dxil" >/dev/null 2>&1 || exit 1
done < build-list.txt
'; then
            DXIL_COUNT=$(find "$DXIL_DIR" -maxdepth 1 -name '*.dxil' | wc -l | tr -d ' ')
            log "precompiled $DXIL_COUNT DXIL shader modules"
        else
            log "warning: Docker dxc compilation unavailable; clearing partial DXIL and falling back to runtime WGSL"
            rm -f "$DXIL_DIR"/*.dxil "$DXIL_DIR"/*.entries
        fi
    fi
fi
rm -rf "$DXIL_DIR/hlsl"

log "cross-compiling Euphoria HD.exe ($TARGET)"
cargo build --release --manifest-path "$WIN_DIR/Cargo.toml" --target "$TARGET" --bin Euphoria_HD
BIN="$WORKSPACE_TARGET/$TARGET/release/Euphoria_HD.exe"
[ -f "$BIN" ] || die "expected binary missing: $BIN"

log "embedding icon and version info into PE resources"
python3 "$WIN_DIR/tools/embed_pe_resources.py" "$BIN" "$ROOT/localization/icon.jpg" "$VERSION"

log "staging package ($PKG_DIR)"
rm -rf "$PKG_DIR" "$ZIP_OUT"
mkdir -p "$PKG_DIR/licenses"
cp "$BIN" "$PKG_DIR/Euphoria HD.exe"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$PKG_DIR/licenses/"
cp -R "$ROOT/licenses/." "$PKG_DIR/licenses/"
rm -f "$PKG_DIR/licenses/libnx-License.txt" "$PKG_DIR/licenses/nx-hbloader-License.txt" 2>/dev/null || true

(cd "$PKG_DIR" && python3 -c '
import zipfile, os
out = "'"$ZIP_OUT"'"
with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for base, _, files in os.walk("."):
        for f in sorted(files):
            full = os.path.join(base, f)
            rel = os.path.relpath(full, ".").replace(os.sep, "/")
            z.write(full, rel)
')

log "done: $ZIP_OUT"
ls -lh "$ZIP_OUT" "$PKG_DIR/Euphoria HD.exe"
