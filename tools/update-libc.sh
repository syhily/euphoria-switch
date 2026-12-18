#!/bin/sh
set -eu
TAG=${1:?usage: update-libc.sh <tag>}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

curl -fsSL "https://static.crates.io/crates/libc/libc-$TAG.crate" | tar xzf - -C "$TMP" --strip-components=1
(cd "$TMP" && patch -p1 --batch --forward --dry-run < "$ROOT/third_party/libc-switch.patch")
echo "patch applies cleanly to $TAG"
echo "to adopt: set LIBC_TAG=$TAG in tools/libc-bootstrap.sh and rebuild"
