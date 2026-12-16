#!/bin/sh
: "${ROOT:?set ROOT to the euphoria-switch checkout}"
export RUSTUP_TOOLCHAIN=nightly-2026-11-25
export CARGO_TARGET_DIR="$ROOT/target"
TARGET_SPEC="$ROOT/engine/targets/aarch64-nintendo-switch-newlib.json"
ROOT="$ROOT" sh "$ROOT/engine/tools/libc-bootstrap.sh"
ROOT="$ROOT" sh "$ROOT/engine/tools/uam-bootstrap.sh"
A64=/opt/devkitpro/devkitA64/bin
export CC_aarch64_nintendo_switch_newlib=$A64/aarch64-none-elf-gcc
export AR_aarch64_nintendo_switch_newlib=$A64/aarch64-none-elf-ar
export PKG_CONFIG_aarch64_nintendo_switch_newlib=/opt/devkitpro/portlibs/switch/bin/aarch64-none-elf-pkg-config
export CFLAGS_aarch64_nintendo_switch_newlib="-march=armv8-a+crc+crypto -fPIE -D__SWITCH__ -I/opt/devkitpro/libnx/include"
export CXX_aarch64_nintendo_switch_newlib=$A64/aarch64-none-elf-g++
export CXXFLAGS_aarch64_nintendo_switch_newlib="$CFLAGS_aarch64_nintendo_switch_newlib"

SRC="$ROOT/target/switch-rust-src/library"
if [ ! -f "$SRC/.euphoria-switch-libc" ]; then
  rm -rf "$ROOT/target/switch-rust-src" && mkdir -p "$ROOT/target/switch-rust-src"
  cp -r "$(rustc --print sysroot)/lib/rustlib/src/rust/library" "$ROOT/target/switch-rust-src/"
  chmod -R u+w "$ROOT/target/switch-rust-src"
  printf '\n# euphoria-switch: devkitA64 newlib types for aarch64 Horizon\nlibc = { path = "../../../engine/third_party/libc" }\n' >> "$SRC/Cargo.toml"
  python3 -I - "$SRC/Cargo.lock" "$ROOT/engine/third_party/libc/Cargo.toml" <<'PY'
import re, sys
lock_path, manifest_path = sys.argv[1], sys.argv[2]
s = open(lock_path).read()
manifest = open(manifest_path).read()
version = re.search(r'^name = "libc"\nversion = "([^"]+)"', manifest, re.M).group(1)
entry = re.search(r'name = "libc"\nversion = "([^"]+)"\nsource = "[^"]+"\nchecksum = "[^"]+"\n', s)
assert entry is not None, "libc entry not found in std's Cargo.lock"
expected = entry.group(1)
sv = lambda v: tuple(int(x) for x in v.split("."))
assert version.split(".")[:2] == expected.split(".")[:2] and sv(version) >= sv(expected), (
    f"libc bootstrap is {version}, but std's Cargo.lock expects {expected}; "
    "update the pinned crate and patch first"
)
s = s.replace(entry.group(0), f'name = "libc"\nversion = "{version}"\n')
open(lock_path, 'w').write(s)
PY
  touch "$SRC/.euphoria-switch-libc"
fi
export __CARGO_TESTS_ONLY_SRC_ROOT="$SRC"
export CARGO_TARGET_AARCH64_NINTENDO_SWITCH_NEWLIB_RUSTFLAGS='--cfg getrandom_backend="custom" -C force-frame-pointers=yes'
BUILD_STD="-Zbuild-std=std,panic_abort -Zjson-target-spec --target $TARGET_SPEC"
