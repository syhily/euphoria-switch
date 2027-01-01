#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

MANIFESTS=(
  Cargo.toml
  macos/Cargo.toml
  windows/Cargo.toml
  linux/Cargo.toml
  switch/Cargo.toml
  tools/bindings/Cargo.toml
)

HOST_OS=$(uname -s)

clippy_root() {
  cargo clippy --workspace --all-targets --locked "$@" -- -D warnings
  cargo clippy -p yu-shader --all-targets --locked --features codegen -- -D warnings
}

clippy_yu_render_matrix() {
  cargo clippy -p yu-render --locked --no-default-features --lib -- -D warnings
  cargo clippy -p yu-render --all-targets --locked --no-default-features --features backend-wgpu -- -D warnings
}

clippy_macos() {
  cargo clippy --manifest-path macos/Cargo.toml --all-targets --locked "$@" -- -D warnings
}

clippy_macos_cross() {
  if [[ "$HOST_OS" == "Darwin" ]]; then
    clippy_macos "$@"
    return
  fi

  local target="x86_64-apple-darwin"
  local work="$ROOT/target/cross-macos"
  local zig_dir="$work/zig"
  local zig_cc="$work/cc"
  local pc_dir="$work/pkgconfig"

  if [[ ! -x "$zig_dir/zig" ]]; then
    mkdir -p "$zig_dir"
    local tarball="$work/zig.tar.xz"
    curl -fsSL https://ziglang.org/download/0.14.0/zig-linux-x86_64-0.14.0.tar.xz -o "$tarball"
    tar -xf "$tarball" -C "$zig_dir" --strip-components=1
    rm -f "$tarball"
  fi

  cat > "$zig_cc" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
zig_bin="__ZIG_DIR__/zig"
args=()
for arg in "$@"; do
  case "$arg" in
    --target=*) ;;
    *) args+=("$arg") ;;
  esac
done
exec "$zig_bin" cc -target x86_64-macos -mmacosx-version-min=10.15 "${args[@]}"
EOF
  sed -i "s|__ZIG_DIR__|$zig_dir|g" "$zig_cc"
  chmod +x "$zig_cc"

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

  export CC_x86_64_apple_darwin="$zig_cc"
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

clippy_linux() {
  cargo clippy --manifest-path linux/Cargo.toml --all-targets --locked "$@" -- -D warnings
}

clippy_linux_cross() {
  shift
  local targets=("$@")
  if [[ ${#targets[@]} -eq 0 ]]; then
    targets=(x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu loongarch64-unknown-linux-gnu)
  fi
  command -v zig >/dev/null 2>&1 || { echo "zig is required for clippy-linux-cross" >&2; exit 1; }
  for target in "${targets[@]}"; do
    (
      source linux/tools/cross-env.sh
      setup_linux_cross_env "$target"
      cargo clippy --manifest-path linux/Cargo.toml --target "$target" --all-targets --locked -- -D warnings
    )
  done
}

mode=${1:-all}
case "$mode" in
  fmt)
    for manifest in "${MANIFESTS[@]}"; do
      cargo fmt --manifest-path "$manifest" --all --check
    done
    ;;
  style)
    shift
    python3 tools/euphoria_rust_style_check.py "$@"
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
    elif [[ "$HOST_OS" == "Linux" ]]; then
      clippy_linux "$@"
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
  clippy-linux)
    shift
    clippy_linux "$@"
    ;;
  clippy-linux-cross)
    clippy_linux_cross "$@"
    ;;
  all)
    "$0" fmt
    "$0" style
    "$0" clippy-root
    if [[ "$HOST_OS" == "Darwin" ]]; then
      clippy_macos
    elif [[ "$HOST_OS" == "Linux" ]]; then
      clippy_linux
    elif [[ "$HOST_OS" == "MINGW"* || "$HOST_OS" == "MSYS"* || "$HOST_OS" == "CYGWIN"* ]]; then
      clippy_windows
    fi
    ;;
  *)
    printf 'usage: %s [fmt|style|clippy-root|clippy-local|clippy-macos|clippy-macos-cross|clippy-windows|clippy-linux|clippy-linux-cross|all]\n' "$0" >&2
    exit 2
    ;;
esac
