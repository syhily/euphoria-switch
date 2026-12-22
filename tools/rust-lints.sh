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
    printf 'usage: %s [fmt|use-blank|clippy-root|clippy-local|clippy-macos|clippy-windows|all]\n' "$0" >&2
    exit 2
    ;;
esac
