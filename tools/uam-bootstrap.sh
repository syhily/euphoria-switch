#!/bin/sh
set -eu
: "${ROOT:?set ROOT to the euphoria-switch checkout}"
UAM="$ROOT/third_party/uam"
PATCH="$ROOT/third_party/uam-switch.patch"
GEN="$ROOT/third_party/uam-generated"
STAMP="$UAM/.euphoria-switch-uam-patch"
COMMIT=${UAM_COMMIT:-5a5afc2}

if [ -f "$STAMP" ] && [ "$STAMP" -nt "$PATCH" ]; then
  exit 0
fi

rm -rf "$UAM"
mkdir -p "$UAM"
curl -fsSL "https://codeload.github.com/devkitPro/uam/tar.gz/$COMMIT" | tar xzf - -C "$UAM" --strip-components=1
cd "$UAM"
git apply "$PATCH" 2>/dev/null || patch -p1 < "$PATCH"

mkdir -p generated/glsl/glcpp
cp -a "$GEN"/. generated/
touch "$STAMP"
echo "uam bootstrap: devkitPro $COMMIT + Switch patch + generated sources ready"
