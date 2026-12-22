#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

WIN_DIR=$(cd "$(dirname "$0")/../../windows" && pwd)
ROOT=$(cd "$WIN_DIR/.." && pwd)

TOOLCHAIN="nightly-2026-11-25"
ARCH="${EUPHORIA_WINDOWS_ARCH:-x86_64}"
while [ "$#" -gt 0 ]; do
    case "$1" in
        --arch)
            [ "$#" -ge 2 ] || { printf '[build-windows] error: --arch requires x86_64 or arm64\n' >&2; exit 1; }
            ARCH="$2"
            shift 2
            ;;
        --arch=*)
            ARCH="${1#*=}"
            shift
            ;;
        -h|--help)
            printf 'usage: %s [--arch x86_64|arm64]\n' "$0"
            exit 0
            ;;
        *)
            printf '[build-windows] error: unknown argument: %s\n' "$1" >&2
            exit 1
            ;;
    esac
done

case "$ARCH" in
    x86_64)
        TARGET="x86_64-pc-windows-gnu"
        ZIG_TARGET="x86_64-windows-gnu"
        CMAKE_PROCESSOR="AMD64"
        PE_MACHINE="0x8664"
        PKG_SUBDIR="Euphoria"
        DEFAULT_WORKSPACE_TARGET="$ROOT/target/windows-gnu-target"
        ;;
    arm64)
        TARGET="aarch64-pc-windows-gnullvm"
        ZIG_TARGET="aarch64-windows-gnu"
        CMAKE_PROCESSOR="ARM64"
        PE_MACHINE="0xaa64"
        PKG_SUBDIR="Euphoria-arm64"
        DEFAULT_WORKSPACE_TARGET="$ROOT/target/windows-arm64-target"
        ;;
    *)
        printf '[build-windows] error: unsupported --arch: %s (expected x86_64 or arm64)\n' "$ARCH" >&2
        exit 1
        ;;
esac

source "$SCRIPT_DIR/version.sh"
VERSION="$APP_VERSION"
DIST_DIR="${EUPHORIA_WINDOWS_DIST:-$ROOT/dist/windows}"
PKG_DIR="$DIST_DIR/$PKG_SUBDIR"
ZIP_OUT="$DIST_DIR/Euphoria-${VERSION}-Windows-${ARCH}.zip"

BUILD_ROOT="$ROOT/target/windows-build"
TOOLS_DIR="$BUILD_ROOT/tools-$ARCH"
WORKSPACE_TARGET="${CARGO_TARGET_DIR:-$DEFAULT_WORKSPACE_TARGET}"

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
sed "s/x86_64-windows-gnu/$ZIG_TARGET/g" "$WIN_DIR/tools/zig-cc.sh" > "$TOOLS_DIR/zig-cc.sh"
cp "$WIN_DIR/tools/zig-ar.sh" "$TOOLS_DIR/zig-ar.sh"
cp "$WIN_DIR/tools/zig-ranlib.sh" "$TOOLS_DIR/zig-ranlib.sh"
sed "s/x86_64-windows-gnu/$ZIG_TARGET/g" "$WIN_DIR/tools/linker.py" > "$TOOLS_DIR/linker.py"
cp "$WIN_DIR/tools/zig-dlltool.sh" "$TOOLS_DIR/dlltool"
ln -sf dlltool "$TOOLS_DIR/x86_64-w64-mingw32-dlltool"
ln -sf dlltool "$TOOLS_DIR/aarch64-w64-mingw32-dlltool"
chmod +x "$TOOLS_DIR/zig-cc.sh" "$TOOLS_DIR/zig-ar.sh" "$TOOLS_DIR/zig-ranlib.sh" "$TOOLS_DIR/linker.py" "$TOOLS_DIR/dlltool"

RES_ROOT="$ROOT/localization"

export PATH="$TOOLS_DIR:$PATH"

FT_BUILD="$BUILD_ROOT/freetype-$ARCH"
FT_CMAKE_DIR="$BUILD_ROOT/ft-cmake-$ARCH"
FT_SRC_DIR="$BUILD_ROOT/ft-src-$ARCH"
if [ ! -f "$FT_BUILD/.stamp" ] || [ ! -f "$FT_BUILD/lib/libfreetype.a" ]; then
    log "locating freetype-sys sources"
    (cd "$WIN_DIR" && cargo fetch --manifest-path "$WIN_DIR/Cargo.toml" >/dev/null 2>&1 || true)
    FT_SRC=$(python3 -c '
import glob, os
m = sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/freetype-sys-0.23.*/freetype2")))
print(m[-1] if m else "")
')
    [ -n "$FT_SRC" ] && [ -f "$FT_SRC/CMakeLists.txt" ] || die "freetype-sys sources not found"
    log "building static FreeType for $ZIG_TARGET via zig cc"
    rm -rf "$FT_CMAKE_DIR" "$FT_BUILD" "$FT_SRC_DIR"
    mkdir -p "$FT_SRC_DIR"
    cp -R "$FT_SRC/." "$FT_SRC_DIR/"
    python3 -c '
import sys
p = sys.argv[1]
s = open(p).read()
s = s.replace("  enable_language(RC)\n", "")
s = s.replace("src/base/ftver.rc)", "src/base/ftdebug.c)")
s = s.replace("cmake_minimum_required(VERSION 3.0...3.5)", "cmake_minimum_required(VERSION 3.10...3.10)")
open(p, "w").write(s)
' "$FT_SRC_DIR/CMakeLists.txt"
    cmake -S "$FT_SRC_DIR" -B "$FT_CMAKE_DIR" \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_C_COMPILER="$TOOLS_DIR/zig-cc.sh" \
        -DCMAKE_SYSTEM_NAME=Windows \
        -DCMAKE_SYSTEM_PROCESSOR="$CMAKE_PROCESSOR" \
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
    cmake --build "$FT_CMAKE_DIR" -j "${CMAKE_BUILD_PARALLEL_LEVEL:-8}" >/dev/null
    cmake --install "$FT_CMAKE_DIR" >/dev/null
    [ -f "$FT_BUILD/lib/libfreetype.a" ] || die "static FreeType build failed"
    touch "$FT_BUILD/.stamp"
fi

export PKG_CONFIG_LIBDIR="$FT_BUILD/lib/pkgconfig"
export PKG_CONFIG_PATH="$FT_BUILD/lib/pkgconfig"
export PKG_CONFIG_ALLOW_CROSS=1
TARGET_LOWER_ENV=$(printf '%s' "$TARGET" | tr '-' '_')
TARGET_UPPER_ENV=$(printf '%s' "$TARGET" | tr 'a-z-' 'A-Z_')
export "CC_${TARGET_LOWER_ENV}=$TOOLS_DIR/zig-cc.sh"
export "AR_${TARGET_LOWER_ENV}=$TOOLS_DIR/zig-ar.sh"
export "CARGO_TARGET_${TARGET_UPPER_ENV}_LINKER=$TOOLS_DIR/linker.py"
export CARGO_TARGET_DIR="$WORKSPACE_TARGET"

mkdir -p "$BUILD_ROOT"
TR_JSON="$BUILD_ROOT/localization_translate.json"
YUSUB_FILE="$BUILD_ROOT/localization.yusub"
TOOL_TARGET="$ROOT/target/desktop-translation-tool"
if [ ! -f "$TR_JSON" ] || [ "$RES_ROOT/translate/metadata.json" -nt "$TR_JSON" ] || [ -n "$(find "$RES_ROOT/translate/scenes" -newer "$TR_JSON" -type f 2>/dev/null | head -n 1)" ]; then
    log "packing translation into translate.json"
    (cd "$ROOT" && CARGO_TARGET_DIR="$TOOL_TARGET" cargo run --locked --release --quiet -p yu-translate --bin pack-translation -- \
        --input "$RES_ROOT/translate" --output "$TR_JSON")
fi
rm -f "$YUSUB_FILE"
if [ -f "$ROOT/game/pac/bn.ypf" ]; then
    log "precompiling translation into yusub"
    (cd "$ROOT" && CARGO_TARGET_DIR="$TOOL_TARGET" cargo run --locked --release --quiet -p yu-devtools --bin yu-yusub -- \
        "$ROOT/game" "$TR_JSON" "$YUSUB_FILE")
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
DXC_WIN_DIR="$BUILD_ROOT/dxc-win-v1.8.2502"
mkdir -p "$DXC_WIN_DIR"
if [ ! -f "$DXC_WIN_DIR/bin/x64/dxcompiler.dll" ] || [ ! -f "$DXC_WIN_DIR/bin/x64/dxil.dll" ] || [ ! -f "$DXC_WIN_DIR/bin/arm64/dxcompiler.dll" ] || [ ! -f "$DXC_WIN_DIR/bin/arm64/dxil.dll" ]; then
    log "downloading Microsoft DirectXShaderCompiler v1.8.2502 (dxcompiler.dll / dxil.dll for Windows x64 and arm64)"
    mkdir -p "$BUILD_ROOT/dxc-download"
    if curl -fL --retry 2 -s -o "$BUILD_ROOT/dxc-download/dxc-1.8.2502-win.zip"         "https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.8.2502/dxc_2025_02_20.zip"; then
        python3 - "$BUILD_ROOT/dxc-download/dxc-1.8.2502-win.zip" "$DXC_WIN_DIR" <<'PYEOF'
import sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
z.extractall(sys.argv[2])
PYEOF
    else
        log "warning: failed to download dxcompiler.dll for bundling"
    fi
fi

if [ "${EUPHORIA_WINDOWS_DXIL:-auto}" != "0" ] && command -v docker >/dev/null 2>&1; then
    DXC_LINUX_DIR="$BUILD_ROOT/dxc-linux-v1.8.2502"
    if [ ! -x "$DXC_LINUX_DIR/bin/dxc" ]; then
        log "downloading Microsoft DirectXShaderCompiler v1.8.2502 (Linux dxc for offline DXIL build)"
        mkdir -p "$BUILD_ROOT/dxc-download"
        curl -fL --retry 2 -s -o "$BUILD_ROOT/dxc-download/dxc-1.8.2502-linux.tar.gz"             "https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.8.2502/linux_dxc_2025_02_20.x86_64.tar.gz"             && rm -rf "$DXC_LINUX_DIR" && mkdir -p "$DXC_LINUX_DIR"             && tar -xzf "$BUILD_ROOT/dxc-download/dxc-1.8.2502-linux.tar.gz" -C "$DXC_LINUX_DIR"             || log "warning: failed to download/extract Linux dxc; DX12 will compile shaders at runtime"
    fi
    if [ -x "$DXC_LINUX_DIR/bin/dxc" ]; then
        log "generating HLSL from WGSL for offline DXIL compilation"
        (cd "$WIN_DIR/tools/dxil-pack" &&             CARGO_TARGET_DIR="$BUILD_ROOT/dxil-pack-target" cargo run --release --quiet --             "$ROOT/crates/yu-render/src/wgpu/shaders" "$DXIL_DIR")
        rm -f "$DXIL_DIR"/*.dxil
        log "compiling DXIL via pinned dxc v1.8.2502 in Docker"
        if docker run --rm --platform linux/amd64 -v "$DXIL_DIR:/work" -v "$DXC_LINUX_DIR:/dxc:ro" ubuntu:latest bash -c '
set -e
cd /work
while IFS=$(printf "\t") read -r rel entry prof id; do
  [ -n "$id" ] || continue
  /dxc/bin/dxc -T "$prof" -E "$entry" -HV 2018 -no-warnings -validator-version 1.8 "/work/$rel" -Fo "/work/$id.dxil" >/dev/null 2>&1 || exit 1
done < build-list.txt
'; then
            DXIL_COUNT=$(find "$DXIL_DIR" -maxdepth 1 -name '*.dxil' | wc -l | tr -d ' ')
            log "precompiled $DXIL_COUNT DXIL shader modules"
            python3 - "$DXIL_DIR" "$ROOT/crates/yu-render/src/wgpu/shaders" <<'PYEOF'
import os, sys

dxil_dir, shader_dir = sys.argv[1], sys.argv[2]

def fnv1a(b):
    h = 0xcbf29ce484222325
    for x in b:
        h ^= x
        h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"

missing = []
for name in [
    "paint.wgsl", "lerp.wgsl", "merge.wgsl", "composite.wgsl", "transform.wgsl",
    "resample.wgsl", "transition.wgsl", "scale_psb.wgsl", "scale_psa.wgsl", "present.wgsl",
]:
    h = fnv1a(open(os.path.join(shader_dir, name), "rb").read())
    if not os.path.isfile(os.path.join(dxil_dir, f"{h}.entries")):
        missing.append(name)
    for ep in ("vs_main", "fs_main"):
        if not os.path.isfile(os.path.join(dxil_dir, f"{h}.{ep}.dxil")):
            missing.append(f"{name}:{ep}")

qh = fnv1a(open(os.path.join(shader_dir, "quad.wgsl"), "rb").read())
for m in (0, 1, 2):
    for op in (0, 1):
        stem = f"{qh}_src{m}_op{op}"
        if not os.path.isfile(os.path.join(dxil_dir, f"{stem}.entries")):
            missing.append(stem)
        for ep in ("vs_main", "fs_main"):
            if not os.path.isfile(os.path.join(dxil_dir, f"{stem}.{ep}.dxil")):
                missing.append(f"{stem}:{ep}")

ex = (
    open(os.path.join(shader_dir, "exact_compose_head.wgsl"), "rb").read() + b"\n"
    + open(os.path.join(shader_dir, "exact_qword_kernels.wgsl"), "rb").read() + b"\n"
    + open(os.path.join(shader_dir, "exact_compose_tail.wgsl"), "rb").read() + b"\n"
)
eh = fnv1a(ex)
if not os.path.isfile(os.path.join(dxil_dir, f"{eh}.entries")) or not os.path.isfile(os.path.join(dxil_dir, f"{eh}.exact_compose_main.dxil")):
    missing.append("exact_compose")

if missing:
    raise SystemExit(f"offline DXIL coverage incomplete: {missing}")
print(f"offline DXIL manifest verified (quad 6 combos + 10 base shaders + exact_compose)")
PYEOF
        else
            rm -f "$DXIL_DIR"/*.dxil "$DXIL_DIR"/*.entries
            die "offline DXIL compilation via Docker dxc failed (Windows requires precompiled D3D12 shaders)"
        fi
    else
        die "Linux dxc not available for offline DXIL build (Windows requires precompiled D3D12 shaders)"
    fi
else
    die "Docker with EUPHORIA_WINDOWS_DXIL is required to build Windows precompiled D3D12 shaders"
fi
rm -rf "$DXIL_DIR/hlsl"

log "cross-compiling Euphoria HD.exe ($TARGET)"
cargo build --release --manifest-path "$WIN_DIR/Cargo.toml" --target "$TARGET" --bin Euphoria_HD
BIN="$WORKSPACE_TARGET/$TARGET/release/Euphoria_HD.exe"
[ -f "$BIN" ] || die "expected binary missing: $BIN"

python3 - "$BIN" "$PE_MACHINE" <<'PYEOF'
import struct, sys
data = open(sys.argv[1], "rb").read(4096)
pe = struct.unpack_from("<I", data, 0x3C)[0]
machine = struct.unpack_from("<H", data, pe + 4)[0]
expected = int(sys.argv[2], 16)
if machine != expected:
    raise SystemExit(f"unexpected PE machine {machine:#x}, expected {expected:#x}")
PYEOF

log "embedding icon and version info into PE resources"
python3 "$WIN_DIR/tools/embed_pe_resources.py" "$BIN" "$ROOT/localization/icon.jpg" "$VERSION"

log "staging package ($PKG_DIR)"
rm -rf "$PKG_DIR" "$ZIP_OUT"
mkdir -p "$PKG_DIR/licenses"
cp "$BIN" "$PKG_DIR/Euphoria HD.exe"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$PKG_DIR/licenses/"
cp -R "$ROOT/licenses/." "$PKG_DIR/licenses/"
rm -f "$PKG_DIR/licenses/libnx-License.txt" "$PKG_DIR/licenses/nx-hbloader-License.txt" 2>/dev/null || true
if [ -f "$DXC_WIN_DIR/LICENSE-MIT.txt" ]; then
    cp "$DXC_WIN_DIR/LICENSE-MIT.txt" "$PKG_DIR/licenses/DirectXShaderCompiler-MIT-License.txt"
fi
if [ -f "$DXC_WIN_DIR/LICENSE-LLVM.txt" ]; then
    cp "$DXC_WIN_DIR/LICENSE-LLVM.txt" "$PKG_DIR/licenses/DirectXShaderCompiler-LLVM-License.txt"
fi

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
