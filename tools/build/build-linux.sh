#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$SCRIPT_DIR/../.." && pwd)
LINUX_DIR="$ROOT/linux"

TOOLCHAIN="nightly-2026-11-25"
ARCH_ARG="${EUPHORIA_LINUX_ARCH:-all}"

while [ "$#" -gt 0 ]; do
    case "$1" in
        --arch)
            [ "$#" -ge 2 ] || { printf '[build-linux] error: --arch requires an architecture\n' >&2; exit 1; }
            ARCH_ARG="$2"
            shift 2
            ;;
        --arch=*)
            ARCH_ARG="${1#*=}"
            shift
            ;;
        -h|--help)
            printf 'usage: %s [--arch x64|arm64|loongarch64|all]\n' "$0"
            printf 'Builds headless (game-free) Linux packages. Default --arch is all.\n'
            exit 0
            ;;
        *)
            printf '[build-linux] error: unknown argument: %s\n' "$1" >&2
            exit 1
            ;;
    esac
done

for cmd in rustup cargo zig python3 tar; do
    command -v "$cmd" >/dev/null 2>&1 || { printf '[build-linux] error: required command not found: %s\n' "$cmd" >&2; exit 1; }
done

source "$SCRIPT_DIR/version.sh"
VERSION="$APP_VERSION"
source "$LINUX_DIR/tools/cross-env.sh"

BUILD_ROOT="$ROOT/target/linux-build"
TOOL_TARGET="$ROOT/target/desktop-translation-tool"
RES_ROOT="$ROOT/localization"
DIST_DIR="${EUPHORIA_LINUX_DIST:-$ROOT/dist/linux}"

mkdir -p "$BUILD_ROOT" "$DIST_DIR"

normalize_arch() {
    case "$1" in
        x64|x86_64) printf 'x86_64-unknown-linux-gnu\n' ;;
        arm64|aarch64) printf 'aarch64-unknown-linux-gnu\n' ;;
        loongarch64|loong64) printf 'loongarch64-unknown-linux-gnu\n' ;;
        *) return 1 ;;
    esac
}

case "$ARCH_ARG" in
    all)
        TARGETS=(x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu loongarch64-unknown-linux-gnu)
        ;;
    *)
        t=$(normalize_arch "$ARCH_ARG") || { printf '[build-linux] error: unsupported --arch %s\n' "$ARCH_ARG" >&2; exit 1; }
        TARGETS=("$t")
        ;;
esac

for target in "${TARGETS[@]}"; do
    rustup target add "$target" --toolchain "$TOOLCHAIN" >/dev/null \
        || { printf '[build-linux] error: failed to install Rust target %s\n' "$target" >&2; exit 1; }
done

log() { printf '[build-linux] %s\n' "$*"; }

YUSUB_FILE="$BUILD_ROOT/localization.yusub"
if [ -f "$ROOT/game/pac/bn.ypf" ]; then
    log "precompiling localization.yusub on host"
    rm -f "$YUSUB_FILE" "$BUILD_ROOT/localization.building.yusub"
    (cd "$ROOT" && env -u PKG_CONFIG_LIBDIR -u PKG_CONFIG_ALLOW_CROSS CARGO_TARGET_DIR="$TOOL_TARGET" \
        cargo run --locked --release --quiet -p yu-translate --bin yu-yusub -- \
        "$ROOT/game" "$RES_ROOT/translate" "$BUILD_ROOT/localization.building.yusub")
    mv "$BUILD_ROOT/localization.building.yusub" "$YUSUB_FILE"
fi

AOT="${EUPHORIA_LINUX_AOT:-auto}"
case "$AOT" in
    auto) if [ -f "$ROOT/game/pac/bn.ypf" ]; then AOT=1; else AOT=0; fi ;;
    0|1) ;;
    *) printf '[build-linux] error: EUPHORIA_LINUX_AOT must be 0, 1, or auto\n' >&2; exit 1 ;;
esac
unset YU_AOT_RS
if [ "$AOT" = "1" ]; then
    mkdir -p "$BUILD_ROOT/aot"
    if [ ! -f "$BUILD_ROOT/aot/yu-native.rs" ] || [ "$ROOT/game/pac/bn.ypf" -nt "$BUILD_ROOT/aot/yu-native.rs" ]; then
        log "generating script AOT source on host"
        (cd "$ROOT" && CARGO_TARGET_DIR="$TOOL_TARGET" cargo run --locked --release --quiet -p yu-vm --bin yu-aot -- \
            "$ROOT/game" "$BUILD_ROOT/aot/yu-native.rs")
    fi
    export YU_AOT_RS="$BUILD_ROOT/aot/yu-native.rs"
fi

WORKSPACE_TARGET="${CARGO_TARGET_DIR:-$LINUX_DIR/target}"
export RUSTUP_TOOLCHAIN="$TOOLCHAIN"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

log "generating SPIR-V shader pack on host at packaging time"
SPV_DIR="$BUILD_ROOT/spv"
SPV_TOOL_TARGET="$BUILD_ROOT/spv-pack-target"
(cd "$ROOT" && env -u PKG_CONFIG_LIBDIR -u PKG_CONFIG_ALLOW_CROSS -u FREETYPE2_STATIC -u RUSTFLAGS \
    CARGO_TARGET_DIR="$SPV_TOOL_TARGET" \
    cargo run --release --locked --manifest-path "$LINUX_DIR/tools/spv-pack/Cargo.toml" --quiet -- \
    "$ROOT/crates/yu-render/src/wgpu/shaders" "$SPV_DIR")
python3 - "$SPV_DIR" <<'PY'
import glob, os, sys
d = sys.argv[1]
manifests = glob.glob(d + "/*.entries")
assert manifests, "no SPIR-V .entries manifests generated"
listed = 0
for m in manifests:
    stem = os.path.basename(m)[: -len(".entries")]
    lines = [l.split()[0] for l in open(m).read().splitlines() if l.strip()]
    assert lines, f"empty manifest {m}"
    for entry in lines:
        f = os.path.join(d, f"{stem}.{entry}.spv")
        assert os.path.isfile(f) and os.path.getsize(f) > 16, f"missing module {f}"
        listed += 1
spv = glob.glob(d + "/*.spv")
assert len(spv) == listed, f"SPIR-V file count {len(spv)} != manifest rows {listed}"
print(f"[build-linux] packaging-time SPIR-V pack verified: {len(spv)} modules across {len(manifests)} manifests")
PY

for target in "${TARGETS[@]}"; do
    (
        setup_linux_cross_env "$target"
        PKG_ARCH="$EUPHORIA_LINUX_PKG_ARCH"

        log "building Euphoria_HD for $target (headless, game-free)"
        cargo build --release --locked --manifest-path "$LINUX_DIR/Cargo.toml" --target "$target" --bin Euphoria_HD

        BIN="$WORKSPACE_TARGET/$target/release/Euphoria_HD"
        [ -f "$BIN" ] || { printf '[build-linux] error: missing binary %s\n' "$BIN" >&2; exit 1; }

        PKG_SUBDIR="Euphoria.HD-Linux-${PKG_ARCH}"
        PKG_DIR="$DIST_DIR/$PKG_SUBDIR"
        TAR_OUT="$DIST_DIR/Euphoria.HD-${VERSION}-Linux-${PKG_ARCH}.tar.gz"
        rm -rf "$PKG_DIR" "$TAR_OUT"
        mkdir -p "$PKG_DIR/licenses"

        cp "$BIN" "$PKG_DIR/Euphoria_HD"
        chmod 0755 "$PKG_DIR/Euphoria_HD"
        cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$PKG_DIR/licenses/"
        cp -R "$ROOT/licenses/." "$PKG_DIR/licenses/"
        rm -f "$PKG_DIR/licenses/libnx-License.txt" "$PKG_DIR/licenses/nx-hbloader-License.txt"
        cp "$ROOT/localization/icon.jpg" "$PKG_DIR/icon.jpg"

        cat > "$PKG_DIR/Euphoria_HD.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Euphoria HD
Comment=Euphoria HD (Linux, Vulkan)
Exec=Euphoria_HD
Icon=euphoria-hd
Terminal=false
Categories=Game;VisualNovel;
EOF

        cat > "$PKG_DIR/README-Linux.txt" <<EOF
Euphoria HD $VERSION for Linux ($PKG_ARCH)

This package never bundles original game data.

Run:
  ./Euphoria_HD --data /path/to/original/game

Or run ./Euphoria_HD without --data on first launch and pick the game folder
in the folder picker (kdialog on KDE Plasma, zenity on GNOME/Ubuntu). The chosen
path is remembered in ~/.local/share/euphoria/game_dir.txt (or under
\$XDG_DATA_HOME/euphoria) and saves are written to ~/.local/share/euphoria/save.

Options:
  --data <dir>       Game directory containing pac/*.ypf (or parent of game/)
  --save <dir>       Override save directory
  EUPHORIA_DATA_DIR  Environment override for the game directory
  EUPHORIA_LINUX_SUPPORT_DIR  Override ~/.local/share/euphoria

Runtime requirements:
  - glibc 2.35 or newer (2.36+ for LoongArch64 new-world ABI)
  - Vulkan 1.x loader and GPU driver (Mesa or NVIDIA proprietary)
  - Wayland or X11 session (both supported at runtime)
  - libasound.so.2 for audio (PipeWire-ALSA or PulseAudio ALSA; audio is optional
    and the game continues without sound if unavailable)

To integrate with the desktop menu, copy Euphoria_HD and icon.jpg to a directory
on your PATH / icon theme and adjust Exec= in Euphoria_HD.desktop.
EOF

        python3 - "$BIN" "$PKG_ARCH" "$PKG_DIR" "$PKG_SUBDIR" "$TAR_OUT" <<'PYEOF'
import os, struct, sys, tarfile

bin_path, pkg_arch, pkg_dir, pkg_subdir, tar_out = sys.argv[1:6]
expected_machines = {"x86_64": 62, "arm64": 183, "loongarch64": 258}
data = open(bin_path, "rb").read()
if data[:4] != b"\x7fELF" or data[4] != 2:
    raise SystemExit(f"{bin_path} is not an ELF64 binary")
machine = struct.unpack_from("<H", data, 18)[0]
expected = expected_machines[pkg_arch]
if machine != expected:
    raise SystemExit(f"ELF machine {machine} != expected {expected} for {pkg_arch}")

for base, dirs, files in os.walk(pkg_dir):
    for name in dirs:
        if name == "game" or name == "pac":
            raise SystemExit(f"game data directory must never be packaged: {os.path.join(base, name)}")
    for name in files:
        if name.endswith(".ypf"):
            raise SystemExit(f"game archive must never be packaged: {name}")

tmp_out = tar_out + ".tmp"
with tarfile.open(tmp_out, "w:gz", compresslevel=9) as tar:
    entries = []
    for base, dirs, files in os.walk(pkg_dir):
        rel_base = os.path.relpath(base, pkg_dir)
        rel_dir = pkg_subdir if rel_base == "." else f"{pkg_subdir}/{rel_base.replace(os.sep, '/')}"
        entries.append((rel_dir, base, True))
        for name in sorted(files):
            full = os.path.join(base, name)
            rel_file = os.path.relpath(full, pkg_dir).replace(os.sep, "/")
            entries.append((f"{pkg_subdir}/{rel_file}", full, False))
    for arcname, full, is_dir in sorted(entries, key=lambda e: e[0]):
        info = tar.gettarinfo(full, arcname)
        if is_dir:
            tar.addfile(info)
        else:
            with open(full, "rb") as f:
                tar.addfile(info, f)
os.replace(tmp_out, tar_out)

with tarfile.open(tar_out, "r:gz") as tar:
    names = tar.getnames()
    if any("/game/" in n or n.endswith("/game") or n.endswith(".ypf") for n in names):
        raise SystemExit(f"forbidden game data entry found in {tar_out}")
    member = tar.getmember(f"{pkg_subdir}/Euphoria_HD")
    if not (member.mode & 0o111):
        raise SystemExit("Euphoria_HD is not executable inside the tarball")
print(f"verified ELF machine={machine} and game-free tarball with {len(names)} entries")
PYEOF

        log "done: $TAR_OUT"
        ls -lh "$TAR_OUT" "$PKG_DIR/Euphoria_HD"
    )
done

unset YU_AOT_RS
