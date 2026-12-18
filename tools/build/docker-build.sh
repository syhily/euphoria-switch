#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
docker build -t euphoria-switch-devkit "$ROOT/tools/build"

docker_args=(
  --rm
  --user "$(id -u):$(id -g)"
  -e CARGO_HOME=/work/target/cargo-home
  -e "EUPHORIA_BUNDLE_GAME=${EUPHORIA_BUNDLE_GAME:-auto}"
  -e "EUPHORIA_AOT=${EUPHORIA_AOT:-auto}"
  -v "$ROOT:/work"
  -w /work
)

KEYSET=${SWITCH_KEYSET:-"$HOME/.switch/prod.keys"}
if [[ ! -r "$KEYSET" ]]; then
  printf 'Missing NSP packaging keys. Set SWITCH_KEYSET to prod.keys exported from your console.\n' >&2
  exit 2
fi
docker_args+=(
  -e SWITCH_KEYSET=/run/euphoria-switch/prod.keys
  -v "$KEYSET:/run/euphoria-switch/prod.keys:ro"
)

docker run "${docker_args[@]}" euphoria-switch-devkit ./tools/build/build.sh "$@"
