#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DOWNLOADS="$ROOT/target/third-party-downloads"
mkdir -p "$DOWNLOADS" "$ROOT/third_party"

SWASH_VERSION=0.2.10
SWASH_SHA256=6c2499c2d826531388872b2268718aed907a39bd785ab0dcfe57fab26283f92e

verify_sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    printf '%s  %s\n' "$1" "$2" | sha256sum -c -
  else
    printf '%s  %s\n' "$1" "$2" | shasum -a 256 -c -
  fi
}

fetch() {
  if [ ! -f "$2" ]; then
    curl --proto '=https' --tlsv1.2 --retry 3 -fL "$1" -o "$2"
  fi
  verify_sha256 "$3" "$2"
}

if [ ! -f "$ROOT/third_party/swash/.euphoria-switch-source" ]; then
  ARCHIVE="$DOWNLOADS/swash-$SWASH_VERSION.crate"
  fetch "https://crates.io/api/v1/crates/swash/$SWASH_VERSION/download" "$ARCHIVE" "$SWASH_SHA256"
  rm -rf "$ROOT/third_party/swash"
  tar -xzf "$ARCHIVE" -C "$ROOT/third_party"
  mv "$ROOT/third_party/swash-$SWASH_VERSION" "$ROOT/third_party/swash"
  patch -d "$ROOT/third_party/swash" -p1 < "$ROOT/patches/swash-$SWASH_VERSION-outline.patch"
  printf '%s\n' "$SWASH_VERSION" > "$ROOT/third_party/swash/.euphoria-switch-source"
fi
