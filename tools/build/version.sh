#!/usr/bin/env bash
_VERSION_SH_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
APP_VERSION=$(awk -F'"' '/^\[workspace\.package\]/{in_pkg=1; next} /^\[/{in_pkg=0} in_pkg && /^version = /{print $2; exit}' "$_VERSION_SH_DIR/../../Cargo.toml")
unset _VERSION_SH_DIR
if [[ ! "$APP_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf '[version] error: invalid or missing workspace version %q in Cargo.toml\n' "$APP_VERSION" >&2
    return 1
fi
export APP_VERSION
