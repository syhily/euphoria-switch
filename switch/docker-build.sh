#!/bin/sh
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
docker build -t euphoria-switch-devkit "$ROOT/switch"
docker run --rm \
  --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/work/target/cargo-home \
  -v "$ROOT:/work" \
  -w /work \
  euphoria-switch-devkit \
  ./switch/build.sh "$@"
