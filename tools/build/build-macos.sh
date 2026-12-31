#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$SCRIPT_DIR/../.." && pwd)
MACOS_DIR="$ROOT/macos"

TOOLCHAIN="nightly-2026-11-25"
TARGET_X86="x86_64-apple-darwin"
TARGET_ARM="aarch64-apple-darwin"
APP_NAME="Euphoria HD"
CARGO_BIN="euphoria-macos"
EXECUTABLE="Euphoria HD"
BUNDLE_ID="org.syhily.euphoria"
source "$SCRIPT_DIR/version.sh"
VERSION="$APP_VERSION"
MIN_MACOS="11.0"

DEPLOYMENT_TARGET_X86="${EUPHORIA_MACOS_MIN_VERSION_X86:-10.15}"
DEPLOYMENT_TARGET_ARM="${EUPHORIA_MACOS_MIN_VERSION_ARM:-11.0}"

DIST_DIR="${EUPHORIA_MACOS_DIST:-$ROOT/dist/macos}"
BUILD_ROOT="$ROOT/target/macos-build"
WORKSPACE_TARGET="$MACOS_DIR/target"
APP_DIR="$DIST_DIR/${APP_NAME}.app"
CONTENTS_DIR="$APP_DIR/Contents"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
GAME_RESOURCE_DIR="$RESOURCES_DIR/game"
FRAMWORKS_DIR="$CONTENTS_DIR/Frameworks"

log() {
    printf '[build-macos] %s\n' "$*"
}

die() {
    printf '[build-macos] error: %s\n' "$*" >&2
    exit 1
}

require_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"
}

for cmd in rustup cargo cmake lipo codesign sips iconutil otool xcrun hdiutil ditto; do
    require_cmd "$cmd"
done

SDK_PATH=$(xcrun --sdk macosx --show-sdk-path)
[ -n "$SDK_PATH" ] && [ -d "$SDK_PATH" ] || die "macOS SDK not found (install Xcode or Command Line Tools)"

for target in "$TARGET_X86" "$TARGET_ARM"; do
    rustup target add "$target" --toolchain "$TOOLCHAIN" >/dev/null 2>&1 \
        || die "failed to install Rust target $target for $TOOLCHAIN"
done

export RUSTUP_TOOLCHAIN="$TOOLCHAIN"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

FREETYPE_SRC=$(python3 -c '
import glob, os
matches = sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/freetype-sys-0.23.*/freetype2")))
print(matches[-1] if matches else "")
')
if [ -z "$FREETYPE_SRC" ] || [ ! -f "$FREETYPE_SRC/CMakeLists.txt" ]; then
    log "locating freetype-sys sources via cargo metadata"
    cargo fetch --manifest-path "$MACOS_DIR/Cargo.toml" >/dev/null
    FREETYPE_SRC=$(python3 -c '
import glob, os
matches = sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/freetype-sys-0.23.*/freetype2")))
print(matches[-1] if matches else "")
')
fi
[ -n "$FREETYPE_SRC" ] && [ -f "$FREETYPE_SRC/CMakeLists.txt" ] \
    || die "could not locate freetype-sys-0.23 sources in Cargo registry cache"

build_freetype_static() {
    local arch="$1"
    local deployment="$2"
    local dest="$BUILD_ROOT/freetype-$arch"
    local stamp="$dest/.stamp-$arch-$deployment"

    if [ -f "$stamp" ] && [ -f "$dest/lib/libfreetype.a" ]; then
        return 0
    fi
    log "building static FreeType for $arch (deployment target $deployment)"
    rm -rf "$dest" "$BUILD_ROOT/freetype-cmake-$arch"
    cmake -Wno-author -Wno-deprecated \
        -S "$FREETYPE_SRC" -B "$BUILD_ROOT/freetype-cmake-$arch" \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_OSX_ARCHITECTURES="$arch" \
        -DCMAKE_OSX_DEPLOYMENT_TARGET="$deployment" \
        -DCMAKE_C_FLAGS="-Wno-macro-redefined" \
        -DBUILD_SHARED_LIBS=OFF \
        -DFT_DISABLE_ZLIB=TRUE \
        -DFT_DISABLE_BZIP2=TRUE \
        -DFT_DISABLE_PNG=TRUE \
        -DFT_DISABLE_HARFBUZZ=TRUE \
        -DFT_DISABLE_BROTLI=TRUE \
        -DCMAKE_INSTALL_PREFIX="$dest" >/dev/null
    cmake --build "$BUILD_ROOT/freetype-cmake-$arch" -j "${CMAKE_BUILD_PARALLEL_LEVEL:-8}" >/dev/null
    cmake --install "$BUILD_ROOT/freetype-cmake-$arch" >/dev/null
    local arch_name
    arch_name=$([ "$arch" = "arm64" ] && printf 'arm64' || printf 'x86_64')
    lipo -archs "$dest/lib/libfreetype.a" | tr ' ' '\n' | grep -qx "$arch_name" \
        || die "FreeType archive $dest/lib/libfreetype.a does not contain $arch_name"
    touch "$stamp"
}

build_freetype_static arm64 "$DEPLOYMENT_TARGET_ARM"
build_freetype_static x86_64 "$DEPLOYMENT_TARGET_X86"

AOT=${EUPHORIA_MACOS_AOT:-auto}
case "$AOT" in
    auto) if [ -f "$ROOT/game/pac/bn.ypf" ]; then AOT=1; else AOT=0; fi ;;
    0|1) ;;
    *) die "EUPHORIA_MACOS_AOT must be auto, 0, or 1" ;;
esac

unset YU_AOT_RS
AOT_CARGO_FLAGS=()
if [ "$AOT" = "1" ]; then
    AOT_DIR="$BUILD_ROOT/aot"
    mkdir -p "$AOT_DIR"
    log "generating script AOT Rust source"
    (cd "$ROOT" && cargo run --locked --release --quiet -p yu-vm --bin yu-aot -- \
        "$ROOT/game" "$AOT_DIR/yu-native.building.rs")
    AOT_CHANGED=0
    for ext in rs yuir; do
        if cmp -s "$AOT_DIR/yu-native.building.$ext" "$AOT_DIR/yu-native.$ext"; then
            rm -f "$AOT_DIR/yu-native.building.$ext"
        else
            mv "$AOT_DIR/yu-native.building.$ext" "$AOT_DIR/yu-native.$ext"
            AOT_CHANGED=1
        fi
    done
    export YU_AOT_RS="$AOT_DIR/yu-native.rs"
    if [ "$AOT_CHANGED" = "1" ]; then
        log "script AOT source updated"
    else
        log "reusing unchanged script AOT cache at $YU_AOT_RS"
    fi
    log "AOT enabled via YU_AOT_RS"
fi

log "precompiling yusub for embedded binary resource"
mkdir -p "$BUILD_ROOT"
YUSUB_FILE="$BUILD_ROOT/localization.yusub"
TOOL_TARGET="$ROOT/target/desktop-translation-tool"
rm -f "$YUSUB_FILE"
if [ -f "$ROOT/game/pac/bn.ypf" ]; then
    (cd "$ROOT" && CARGO_TARGET_DIR="$TOOL_TARGET" cargo run --locked --release --quiet -p yu-translate --bin yu-yusub -- \
        "$ROOT/game" "$ROOT/localization/translate" "$YUSUB_FILE")
fi

export LIBZ_SYS_STATIC=0
export PKG_CONFIG_ALLOW_CROSS=1
export CARGO_TARGET_DIR="$WORKSPACE_TARGET"
export MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS"

build_slice() {
    local target="$1"
    local env_arch="$2"
    local deployment="$3"
    local prefix="$BUILD_ROOT/freetype-$env_arch"
    local pc_dir="$prefix/lib/pkgconfig"

    export PKG_CONFIG_PATH="$pc_dir"
    export "PKG_CONFIG_PATH_${target//-/_}=$pc_dir"
    export "MACOSX_DEPLOYMENT_TARGET_${target//-/_}=$deployment"
    if [ "$deployment" != "$MIN_MACOS" ]; then
        export CFLAGS="-mmacosx-version-min=$deployment"
        export CXXFLAGS="-mmacosx-version-min=$deployment"
    else
        unset CFLAGS CXXFLAGS || true
    fi

    log "cargo build --release --target $target"
    EUPHORIA_MACOS_UNIVERSAL=1 cargo build --release --manifest-path "$MACOS_DIR/Cargo.toml" \
        --target "$target" --bin "$CARGO_BIN" --locked

    local bin="$WORKSPACE_TARGET/$target/release/$CARGO_BIN"
    [ -f "$bin" ] || die "expected binary missing: $bin"
    lipo -archs "$bin" | tr ' ' '\n' | grep -qx "$env_arch" || die "slice $bin is not $env_arch"
}

build_slice "$TARGET_X86" x86_64 "$DEPLOYMENT_TARGET_X86"
build_slice "$TARGET_ARM" arm64 "$DEPLOYMENT_TARGET_ARM"
unset YU_AOT_RS

mkdir -p "$BUILD_ROOT/universal"
UNIVERSAL_BIN="$BUILD_ROOT/universal/$EXECUTABLE"
lipo -create \
    "$WORKSPACE_TARGET/$TARGET_X86/release/$CARGO_BIN" \
    "$WORKSPACE_TARGET/$TARGET_ARM/release/$CARGO_BIN" \
    -output "$UNIVERSAL_BIN"
lipo -info "$UNIVERSAL_BIN"

python3 - "$UNIVERSAL_BIN" <<'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
magic, nfat = struct.unpack_from(">II", data, 0)
assert magic == 0xCAFEBABE, f"not a fat binary: {magic:#x}"
sizes = {}
for i in range(nfat):
    cputype, _, aoff, _, _ = struct.unpack_from(">IIIII", data, 8 + 20 * i)
    ncmds = struct.unpack_from("<I", data, aoff + 16)[0]
    pos = aoff + 32
    found = 0
    for _ in range(ncmds):
        cmd, cmdsize = struct.unpack_from("<II", data, pos)
        if cmd == 0x19:
            nsects = struct.unpack_from("<I", data, pos + 64)[0]
            sp = pos + 72
            for _ in range(nsects):
                name = data[sp:sp + 16].split(b"\0")[0]
                if name == b"__yulocal":
                    _, ssize = struct.unpack_from("<QQ", data, sp + 32)
                    found = max(found, ssize)
                sp += 80
        pos += cmdsize
    sizes[cputype] = found
assert sizes.get(0x01000007, 0) == 0, f"x86_64 must not embed localization pack: {sizes}"
assert sizes.get(0x0100000C, 0) > 0, f"arm64 must embed localization pack: {sizes}"
print(f"[build-macos] shared localization pack embedded once: {sizes[0x0100000C] / 1024 / 1024:.1f} MiB")
PY

BUNDLE=${EUPHORIA_MACOS_BUNDLE_GAME:-1}
case "$BUNDLE" in
    auto) if [ -d "$ROOT/game/pac" ]; then BUNDLE=1; else BUNDLE=0; fi ;;
    0|1) ;;
    *) die "EUPHORIA_MACOS_BUNDLE_GAME must be auto, 0, or 1" ;;
esac

DMG=${EUPHORIA_MACOS_DMG:-1}
case "$DMG" in
    0|1) ;;
    *) die "EUPHORIA_MACOS_DMG must be 0 or 1" ;;
esac

FULL_DMG_OUT="$DIST_DIR/Euphoria.HD-${VERSION}-macOS-universal.dmg"
HEADLESS_DMG_OUT="$DIST_DIR/Euphoria.HD-${VERSION}-macOS-universal-headless.dmg"

create_dmg() {
    local volname="$1"
    local out="$2"
    local stage_dir="$BUILD_ROOT/dmg-stage"
    rm -rf "$stage_dir"
    mkdir -p "$stage_dir"
    ditto "$APP_DIR" "$stage_dir/$APP_NAME.app"
    ln -s /Applications "$stage_dir/Applications"
    rm -f "$out"
    log "creating compressed DMG image: $out"
    hdiutil create -quiet -fs HFS+ -format UDZO -srcfolder "$stage_dir" -volname "$volname" "$out"
    rm -rf "$stage_dir"
    hdiutil verify -quiet "$out"
    log "archive: $out"
}

log "assembling ${APP_DIR} (headless layout without game/)"
rm -rf "$APP_DIR" "$DIST_DIR/Euphoria.app"
rm -f "$DIST_DIR/Euphoria-${VERSION}-macOS-universal.zip" "$DIST_DIR/Euphoria HD-${VERSION}-macOS-universal.zip" \
    "$DIST_DIR/${APP_NAME}-${VERSION}-macOS-universal.dmg" "$DIST_DIR/${APP_NAME}-${VERSION}-macOS-universal-headless.dmg" \
    "$FULL_DMG_OUT" "$HEADLESS_DMG_OUT"
mkdir -p "$CONTENTS_DIR/MacOS" "$RESOURCES_DIR/licenses"
cp "$UNIVERSAL_BIN" "$CONTENTS_DIR/MacOS/$EXECUTABLE"
chmod 755 "$CONTENTS_DIR/MacOS/$EXECUTABLE"

cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$RESOURCES_DIR/licenses/"
cp -R "$ROOT/licenses/." "$RESOURCES_DIR/licenses/"

PRECOMPILE_SHADERS=${EUPHORIA_MACOS_PRECOMPILE_SHADERS:-1}
if [ "$PRECOMPILE_SHADERS" = "1" ]; then
    log "precompiling Metal shader libraries (.metallib) into Resources/metallib"
    if ! xcrun -sdk macosx metal --version >/dev/null 2>&1; then
        die "Metal command-line toolchain not found. Run: xcodebuild -downloadComponent MetalToolchain"
    fi
    mkdir -p "$RESOURCES_DIR/metallib"
    (cd "$ROOT" && RUSTUP_TOOLCHAIN="$TOOLCHAIN" cargo run --release --locked -p yu-shader \
        --features codegen --bin shader-pack --quiet -- msl "$RESOURCES_DIR/metallib")
    (cd "$ROOT" && RUSTUP_TOOLCHAIN="$TOOLCHAIN" cargo run --release --locked -p yu-shader \
        --features codegen --bin shader-plan --quiet -- \
        --verify "$RESOURCES_DIR/metallib" --target metallib --expect-binaries)
fi

if [ -f "$ROOT/localization/icon.jpg" ]; then
    log "generating icon.icns"
    ICONSET="$BUILD_ROOT/icon.iconset"
    ICON_PNG="$BUILD_ROOT/icon-src.png"
    rm -rf "$ICONSET"
    mkdir -p "$ICONSET"
    sips -s format png "$ROOT/localization/icon.jpg" --out "$ICON_PNG" >/dev/null
    for size in 16 32 128 256 512; do
        sips -s format png -z "$size" "$size" "$ICON_PNG" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
        double=$((size * 2))
        sips -s format png -z "$double" "$double" "$ICON_PNG" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET" -o "$RESOURCES_DIR/icon.icns"
    [ -f "$RESOURCES_DIR/icon.icns" ] || die "iconutil failed to produce icon.icns"
fi
rmdir "$FRAMWORKS_DIR" 2>/dev/null || true

cat > "$CONTENTS_DIR/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string>
        <string>zh-Hans</string>
        <string>zh-Hant</string>
        <string>ja</string>
    </array>
    <key>CFBundleExecutable</key>
    <string>${EXECUTABLE}</string>
    <key>CFBundleIconFile</key>
    <string>icon.icns</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>Euphoria HD</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>NSHumanReadableCopyright</key>
    <string>Copyright © CLOCKUP</string>
    <key>LSMinimumSystemVersion</key>
    <string>${MIN_MACOS}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

for locale in en zh-Hans zh-Hant ja; do
    LP="$RESOURCES_DIR/${locale}.lproj"
    mkdir -p "$LP"
    cat > "$LP/InfoPlist.strings" <<EOF
"CFBundleName" = "${APP_NAME}";
"CFBundleDisplayName" = "${APP_NAME}";
EOF
done
plutil -lint "$CONTENTS_DIR/Info.plist" >/dev/null || die "Info.plist is invalid"

codesign --force --deep --sign - --timestamp=none "$APP_DIR" >/dev/null
codesign --verify --deep --strict "$APP_DIR" >/dev/null 2>&1 || log "ad-hoc codesign verification warning (non-fatal locally)"

[ ! -e "$GAME_RESOURCE_DIR" ] || die "headless bundle must not contain $GAME_RESOURCE_DIR"
if [ "$DMG" = "1" ]; then
    create_dmg "$APP_NAME Headless" "$HEADLESS_DMG_OUT"
fi

if [ "$BUNDLE" = "1" ]; then
    [ -d "$ROOT/game/pac" ] || die "EUPHORIA_MACOS_BUNDLE_GAME=1 requires local game/pac"
    log "bundling game data into the app bundle (several GB)"
    mkdir -p "$GAME_RESOURCE_DIR/pac"
    for name in yscfg.dat yssfs.dat; do
        if [ -f "$ROOT/game/$name" ]; then
            cp "$ROOT/game/$name" "$GAME_RESOURCE_DIR/$name"
        fi
    done
    rsync -a --exclude='.DS_Store' --exclude='*.bak' "$ROOT/game/pac/" "$GAME_RESOURCE_DIR/pac/"
    codesign --force --deep --sign - --timestamp=none "$APP_DIR" >/dev/null
    codesign --verify --deep --strict "$APP_DIR" >/dev/null 2>&1 || log "ad-hoc codesign verification warning (non-fatal locally)"
    if [ "$DMG" = "1" ]; then
        create_dmg "$APP_NAME" "$FULL_DMG_OUT"
    fi
fi

log "done: $APP_DIR"
lipo -info "$CONTENTS_DIR/MacOS/$EXECUTABLE"
NON_SYSTEM_DEPS=$(otool -L "$CONTENTS_DIR/MacOS/$EXECUTABLE" | tail -n +2 | awk '{print $1}' | grep -v '^/System/Library/' | grep -v '^/usr/lib/' || true)
if [ -n "$NON_SYSTEM_DEPS" ]; then
    die "unexpected non-system dynamic library dependencies:\n$NON_SYSTEM_DEPS"
fi
