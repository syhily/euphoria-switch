#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)

build_args=()
for name in LIBUAM_REPO LIBUAM_COMMIT; do
  if [[ -n "${!name:-}" ]]; then build_args+=(--build-arg "$name=${!name}"); fi
done
IMAGE=$(docker build -q ${build_args[@]+"${build_args[@]}"} "$ROOT/tools/uam" | tail -1)
trap 'docker image rm "$IMAGE" >/dev/null' EXIT

docker run --rm --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/work/target/cargo-home \
  -v "$ROOT:/work" \
  -w /work \
  "$IMAGE" ./tools/uam/build.sh
