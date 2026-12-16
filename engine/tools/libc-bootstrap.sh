#!/bin/sh
# Fetch the published rust-libc release at the pinned tag and apply the
# minimal Switch patch. No vendored upstream source is stored in git.
set -eu
: "${ROOT:?set ROOT to the euphoria-switch checkout}"
LIBC="$ROOT/engine/third_party/libc"
PATCH="$ROOT/engine/third_party/libc-switch.patch"
STAMP="$LIBC/.euphoria-switch-libc-patch"
TAG=${LIBC_TAG:-0.2.191}

if [ -f "$STAMP" ] && [ -f "$PATCH" ] && [ "$STAMP" -nt "$PATCH" ] && [ "$(cat "$STAMP")" = "$TAG" ]; then
  exit 0
fi

rm -rf "$LIBC"
mkdir -p "$LIBC"
curl -fsSL "https://static.crates.io/crates/libc/libc-$TAG.crate" | tar xzf - -C "$LIBC" --strip-components=1
cd "$LIBC"
patch -p1 --batch --forward < "$PATCH"
printf '%s\n' "$TAG" > "$STAMP"
echo "libc bootstrap: crates.io $TAG + Switch patch ready"
