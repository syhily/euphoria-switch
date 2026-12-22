#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

MANIFESTS=(
  Cargo.toml
  macos/Cargo.toml
  windows/Cargo.toml
  switch/Cargo.toml
  macos/tools/metallib-pack/Cargo.toml
  windows/tools/dxil-pack/Cargo.toml
)

HOST_OS=$(uname -s)

clippy_root() {
  cargo clippy --workspace --all-targets --locked "$@" -- -D warnings
}

clippy_yu_render_matrix() {
  for feat in "" "backend-soft" "backend-wgpu" "backend-soft,backend-wgpu"; do
    cargo clippy -p yu-render --all-targets --locked --no-default-features --features "$feat" -- -D warnings
  done
}

clippy_macos() {
  cargo clippy --manifest-path macos/Cargo.toml --all-targets --locked "$@" -- -D warnings
}

clippy_macos_cross() {
  local target="x86_64-apple-darwin"
  local work="$ROOT/target/cross-macos"
  local zig_dir="$work/zig"
  local zig_cc="$work/cc"
  local zig_ar="$work/ar"
  local pc_dir="$work/pkgconfig"

  if [[ ! -x "$zig_dir/zig" ]]; then
    mkdir -p "$zig_dir"
    local tarball="$work/zig.tar.xz"
    curl -fsSL https://ziglang.org/download/0.14.0/zig-linux-x86_64-0.14.0.tar.xz -o "$tarball"
    tar -xf "$tarball" -C "$zig_dir" --strip-components=1
    rm -f "$tarball"
  fi

  cat > "$zig_cc" <<EOF
#!/usr/bin/env bash
args=()
for arg in "\$@"; do
  case "$arg" in
    --target=*) ;;
    *) args+=("$arg") ;;
  esac
done
exec "$zig_dir/zig" cc -target x86_64-macos -mmacosx-version-min=10.15 "\${args[@]}"
EOF
  chmod +x "$zig_cc"

  cat > "$zig_ar" <<EOF
#!/usr/bin/env bash
args=()
for arg in "\$@"; do
  case "$arg" in
    -out:*) args+=("\${arg#-out:}") ;;
    -nologo) ;;
    *) args+=("$arg") ;;
  esac
done
exec "$zig_dir/zig" ar "\${args[@]}"
EOF
  chmod +x "$zig_ar"

  cargo fetch --manifest-path macos/Cargo.toml --locked --target "$target"
  local ft_include
  ft_include=$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" -type d -path '*/freetype-sys-0.23.*/freetype2/include' | sort | tail -1)
  if [[ -z "$ft_include" ]]; then
    echo "freetype-sys headers not found in cargo registry" >&2
    exit 1
  fi

  mkdir -p "$pc_dir"
  cat > "$pc_dir/freetype2.pc" <<EOF
prefix=/usr
libdir=/usr/lib
includedir=$ft_include

Name: freetype2
Description: freetype headers for cross clippy
Version: 26.2.20
Libs: -L\${libdir} -lfreetype
Cflags: -I\${includedir}
EOF
  cat > "$pc_dir/zlib.pc" <<EOF
prefix=/usr
libdir=/usr/lib
includedir=/usr/include

Name: zlib
Description: zlib for cross clippy
Version: 1.3.1
Libs: -L\${libdir} -lz
Cflags: -I\${includedir}
EOF

  export CC_x86_64_apple_darwin="$zig_cc"
  export AR_x86_64_apple_darwin="$zig_ar"
  export PKG_CONFIG_PATH="$pc_dir"
  export PKG_CONFIG_ALLOW_CROSS=1
  export LIBZ_SYS_STATIC=1

  cargo clippy --manifest-path macos/Cargo.toml --target "$target" --all-targets --locked "$@" -- -D warnings
}

clippy_windows() {
  cargo clippy --manifest-path windows/Cargo.toml --all-targets --locked \
    --config 'target.x86_64-pc-windows-msvc.freetype.rustc-link-lib=["freetype"]' \
    "$@" -- -D warnings
}

mode=${1:-all}
case "$mode" in
  fmt)
    for manifest in "${MANIFESTS[@]}"; do
      cargo fmt --manifest-path "$manifest" --all --check
    done
    ;;
  use-blank)
    files=$(find crates macos/src macos/tools windows/src windows/tests windows/tools switch/src -name '*.rs' -type f)
    awk -f tools/check_use_blank.awk $files
    ;;
  clippy-root)
    shift
    clippy_root "$@"
    clippy_yu_render_matrix
    ;;
  clippy-local)
    shift
    clippy_root "$@"
    if [[ "$HOST_OS" == "Darwin" ]]; then
      clippy_macos "$@"
    elif [[ "$HOST_OS" == "MINGW"* || "$HOST_OS" == "MSYS"* || "$HOST_OS" == "CYGWIN"* ]]; then
      clippy_windows "$@"
    fi
    ;;
  clippy-macos)
    shift
    clippy_macos "$@"
    ;;
  clippy-macos-cross)
    shift
    clippy_macos_cross "$@"
    ;;
  clippy-windows)
    shift
    clippy_windows "$@"
    ;;
  all)
    "$0" fmt
    "$0" use-blank
    "$0" clippy-root
    if [[ "$HOST_OS" == "Darwin" ]]; then
      clippy_macos
    elif [[ "$HOST_OS" == "MINGW"* || "$HOST_OS" == "MSYS"* || "$HOST_OS" == "CYGWIN"* ]]; then
      clippy_windows
    fi
    ;;
  *)
    printf 'usage: %s [fmt|use-blank|clippy-root|clippy-local|clippy-macos|clippy-macos-cross|clippy-windows|all]\n' "$0" >&2
    exit 2
    ;;
esac
