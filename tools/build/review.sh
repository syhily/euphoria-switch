#!/bin/sh
set -eu
exec "$(dirname "$0")/yu-translate-cli.sh" review "$@"
