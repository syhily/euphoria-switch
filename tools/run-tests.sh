#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

MODE=${1:-default}

case "$MODE" in
  default)
    bash tools/rust-lints.sh all
    cargo test --workspace --tests --profile fast --locked --no-fail-fast
    ;;
  gpu)
    cargo test -p yu-render --features backend-wgpu --test wgpu --locked -- --test-threads=4
    ;;
  aot)
    FIXTURE_DIR="$ROOT/target/aot-fixture-game"
    OUT_RS="$ROOT/target/yu-native.rs"
    cargo run --locked -p yu-test-support --bin aot-fixture -- "$FIXTURE_DIR"
    cargo run --locked -p yu-vm --bin yu-aot -- "$FIXTURE_DIR" "$OUT_RS"
    YU_AOT_RS="$OUT_RS" cargo clippy -p yu-vm -p yu-model -p yu-engine --all-targets --locked -- -D warnings
    YU_AOT_RS="$OUT_RS" cargo test -p yu-vm --tests --locked --no-fail-fast
    ;;
  soak)
    shift
    cargo build --release --manifest-path macos/Cargo.toml --bin macos-soak --locked
    ./macos/target/release/macos-soak --data game --save "${SOAK_SAVE:-$ROOT/target/macos-soak-save}" \
      --tier "${SOAK_TIER:-smoke}" --out "${SOAK_OUT:-$ROOT/target/macos-soak}" "$@"
    ;;
  *)
    printf 'usage: %s [default|gpu|aot|soak]\n' "$0" >&2
    exit 2
    ;;
esac
