#!/usr/bin/env sh
# Safe uninstaller for Magpie Deck (delegates to install.sh --action uninstall)
set -e
ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"
exec sh "$ROOT_DIR/install.sh" --action uninstall "$@"
