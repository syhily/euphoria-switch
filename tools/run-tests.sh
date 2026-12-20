#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

MODE=${1:-default}

case "$MODE" in
  default)
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    for feat in "" "backend-soft" "backend-wgpu" "backend-soft,backend-wgpu"; do
      cargo clippy -p yu-render --all-targets --locked --no-default-features --features "$feat" -- -D warnings
    done
    cargo test --workspace --tests --profile fast --locked --no-fail-fast
    ;;
  quick)
    YU_MATRIX_TIER=quick cargo test --workspace --tests --profile fast --locked --no-fail-fast
    ;;
  gpu)
    cargo test -p yu-render --features backend-wgpu --test wgpu --locked -- --test-threads=4
    cargo test -p yu-engine --test capture --locked -- gpu_ --test-threads=4
    ;;
  aot)
    FIXTURE_DIR="$ROOT/target/aot-fixture-game"
    OUT_RS="$ROOT/target/yu-native.rs"
    cargo run --locked -p yu-vm --bin aot-fixture -- "$FIXTURE_DIR"
    cargo run --locked -p yu-vm --bin yu-aot -- "$FIXTURE_DIR" "$OUT_RS"
    YU_AOT_RS="$OUT_RS" cargo clippy -p yu-vm -p yu-model -p yu-engine --all-targets --locked -- -D warnings
    YU_AOT_RS="$OUT_RS" cargo test -p yu-vm --tests --locked --no-fail-fast
    ;;
  *)
    printf 'usage: %s [default|quick|gpu|aot]\n' "$0" >&2
    exit 2
    ;;
esac
