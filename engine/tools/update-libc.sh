#!/bin/sh
# Verify the Switch patch applies to another published libc release.
# Usage: update-libc.sh <tag>   (e.g. update-libc.sh 0.2.191)
set -eu
TAG=${1:?usage: update-libc.sh <tag>}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

curl -fsSL "https://static.crates.io/crates/libc/libc-$TAG.crate" | tar xzf - -C "$TMP" --strip-components=1
(cd "$TMP" && git apply --check "$ROOT/engine/third_party/libc-switch.patch" || patch -p1 --dry-run < "$ROOT/engine/third_party/libc-switch.patch")
echo "patch applies cleanly to $TAG"
echo "to adopt: set LIBC_TAG=$TAG and delete engine/third_party/libc/.euphoria-switch-libc-patch"
