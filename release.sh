#!/usr/bin/env sh
# Magpie Deck (鹊枢) Dual-Track Release Entry (POSIX sh)
set -e
ROOT="$(cd "$(dirname "$0")" && pwd)"
exec node "$ROOT/scripts/release.mjs" "$@"
