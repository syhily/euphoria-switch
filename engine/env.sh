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
  python3 -I - "$SRC/Cargo.lock" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
s, n = re.subn(r'name = "libc"\nversion = "[^"]+"\nsource = "[^"]+"\nchecksum = "[^"]+"\n', 'name = "libc"\nversion = "0.2.191"\n', s)
assert n == 1, "libc entry not found in std's Cargo.lock"
open(p, 'w').write(s)
PY
  touch "$SRC/.euphoria-switch-libc"
fi
export __CARGO_TESTS_ONLY_SRC_ROOT="$SRC"
export CARGO_TARGET_AARCH64_NINTENDO_SWITCH_NEWLIB_RUSTFLAGS='--cfg getrandom_backend="custom" -C force-frame-pointers=yes'
BUILD_STD="-Zbuild-std=std,panic_abort -Zjson-target-spec --target $TARGET_SPEC"
