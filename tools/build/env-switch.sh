#!/bin/sh
: "${ROOT:?set ROOT to the euphoria-switch checkout}"
export RUSTUP_TOOLCHAIN=nightly-2026-11-25
export CARGO_TARGET_DIR="$ROOT/target"
SWITCH_MANIFEST="$ROOT/switch/Cargo.toml"
TARGET_SPEC="$ROOT/switch/aarch64-nintendo-switch-newlib.json"
A64=/opt/devkitpro/devkitA64/bin
export CC_aarch64_nintendo_switch_newlib=$A64/aarch64-none-elf-gcc
export AR_aarch64_nintendo_switch_newlib=$A64/aarch64-none-elf-ar
export PKG_CONFIG_aarch64_nintendo_switch_newlib=/opt/devkitpro/portlibs/switch/bin/aarch64-none-elf-pkg-config
export CFLAGS_aarch64_nintendo_switch_newlib="-march=armv8-a+crc+crypto -fPIE -D__SWITCH__ -I/opt/devkitpro/libnx/include"
export CXX_aarch64_nintendo_switch_newlib=$A64/aarch64-none-elf-g++
export CXXFLAGS_aarch64_nintendo_switch_newlib="$CFLAGS_aarch64_nintendo_switch_newlib"

LIBC_GIT=${LIBC_GIT:-https://github.com/syhily/rust-libc}
LIBC_LOCK="$ROOT/switch/Cargo.lock"
LIBC_VERSION=$(awk '/^name = "libc"$/ && !f { f = 1; next } f && /^version = / { gsub(/version = |"/, ""); print; exit }' "$LIBC_LOCK")
LIBC_SOURCE=$(awk '/^name = "libc"$/ && !f { f = 1; next } f && /^source = / { sub(/^source = "/, ""); sub(/"$/, ""); print; exit }' "$LIBC_LOCK")
case "$LIBC_SOURCE" in
  "git+$LIBC_GIT?branch=switch#"*) ;;
  *)
    printf 'Cargo.lock must take libc from %s (branch switch), not %s\n' "$LIBC_GIT" "${LIBC_SOURCE:-the registry}" >&2
    exit 2
    ;;
esac

SRC="$ROOT/target/switch-rust-src/library"
STAMP="$SRC/.euphoria-switch-libc"
if [ "$(cat "$STAMP" 2>/dev/null)" != "$LIBC_SOURCE" ]; then
  rm -rf "$ROOT/target/switch-rust-src" && mkdir -p "$ROOT/target/switch-rust-src"
  cp -r "$(rustc --print sysroot)/lib/rustlib/src/rust/library" "$ROOT/target/switch-rust-src/"
  chmod -R u+w "$ROOT/target/switch-rust-src"
  printf '\n# euphoria-switch: devkitA64 newlib types for aarch64 Horizon\nlibc = { git = "%s", branch = "switch" }\n' "$LIBC_GIT" >> "$SRC/Cargo.toml"
  python3 -I - "$SRC/Cargo.lock" "$LIBC_VERSION" "$LIBC_SOURCE" <<'PY'
import re, sys
lock_path, version, source = sys.argv[1:4]
s = open(lock_path).read()
entry = re.search(r'name = "libc"\nversion = "([^"]+)"\nsource = "[^"]+"\nchecksum = "[^"]+"\n', s)
assert entry is not None, "libc entry not found in std's Cargo.lock"
expected = entry.group(1)
sv3 = lambda v: tuple(int(x) for x in v.split("."))
assert version.split(".")[:2] == expected.split(".")[:2] and sv3(version) >= sv3(expected), (
    f"the libc patch is {version}, but std's Cargo.lock expects {expected}"
)
s = s.replace(entry.group(0), f'name = "libc"\nversion = "{version}"\nsource = "{source}"\n')
open(lock_path, 'w').write(s)
PY
  printf '%s\n' "$LIBC_SOURCE" > "$STAMP"
fi
export __CARGO_TESTS_ONLY_SRC_ROOT="$SRC"
export CARGO_TARGET_AARCH64_NINTENDO_SWITCH_NEWLIB_RUSTFLAGS='--cfg getrandom_backend="custom" -C force-frame-pointers=yes'
BUILD_STD="-Zbuild-std=std,panic_abort -Zjson-target-spec --target $TARGET_SPEC"
