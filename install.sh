#!/usr/bin/env sh
# Hardened atomic installer, updater, health doctor & uninstaller for Magpie Deck (macOS / Linux)
set -e

ACTION="install"
OFFLINE_ZIP=""
SHA256_SUMS=""
EXPECTED_SHA256=""
INSTALL_DIR="${HOME}/.local/share/magpie-deck"
BIN_DIR="${HOME}/.local/bin"
PURGE_DATA=0
ASSUME_YES=0

while [ $# -gt 0 ]; do
  case "$1" in
    --action) ACTION="$2"; shift 2 ;;
    --offline-zip) OFFLINE_ZIP="$2"; shift 2 ;;
    --sha256-sums) SHA256_SUMS="$2"; shift 2 ;;
    --expected-sha256) EXPECTED_SHA256="$2"; shift 2 ;;
    --install-dir) INSTALL_DIR="$2"; shift 2 ;;
    --bin-dir) BIN_DIR="$2"; shift 2 ;;
    --purge-data) PURGE_DATA=1; shift 1 ;;
    --yes|-y) ASSUME_YES=1; shift 1 ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
done

assert_safe_dir() {
  target="$1"
  label="$2"
  case "$target" in
    ""|"/"|"$HOME"|"/usr"|"/usr/local"|"/tmp"|"/var"|"/etc")
      echo "Refusing dangerous $label: '$target'" >&2
      exit 1
      ;;
  esac
}

assert_safe_dir "$INSTALL_DIR" "INSTALL_DIR"
assert_safe_dir "$BIN_DIR" "BIN_DIR"
DECK_HOME="${MAGPIE_DECK_HOME:-${HOME}/.magpie-deck}"

if [ "$ACTION" = "status" ]; then
  CLI_FILE="${INSTALL_DIR}/apps/daemon/src/cli.mjs"
  INSTALLED=0
  VER="not-installed"
  if [ -f "$CLI_FILE" ]; then
    INSTALLED=1
    VER="$(node "$CLI_FILE" --version 2>/dev/null || echo 'unhealthy')"
  fi
  echo "Magpie Deck InstallDir : $INSTALL_DIR (installed=$INSTALLED)"
  echo "Installed Version      : $VER"
  echo "CLI Shim               : ${BIN_DIR}/magpie-deckd (exists=$([ -x "${BIN_DIR}/magpie-deckd" ] && echo true || echo false))"
  echo "Runtime Home (kept)    : $DECK_HOME (exists=$([ -d "$DECK_HOME" ] && echo true || echo false))"
  exit 0
fi

if [ "$ACTION" = "uninstall" ]; then
  rm -f "${BIN_DIR}/magpie-deckd" "${BIN_DIR}/magpie-deck-stage"
  rm -rf "$INSTALL_DIR"
  echo "Removed program directory: $INSTALL_DIR"
  if [ "$PURGE_DATA" -eq 1 ]; then
    assert_safe_dir "$DECK_HOME" "MAGPIE_DECK_HOME"
    if [ "$ASSUME_YES" -ne 1 ] && [ -t 0 ]; then
      printf "Delete runtime data at '%s'? [y/N] " "$DECK_HOME"
      read ans
      case "$ans" in
        y|Y|yes|YES) ;;
        *) echo "Skipped purging $DECK_HOME."; exit 0 ;;
      esac
    fi
    rm -rf "$DECK_HOME"
    echo "Purged runtime data: $DECK_HOME"
  else
    echo "Preserved user data at $DECK_HOME (pass --purge-data to delete)."
  fi
  exit 0
fi

if ! command -v node >/dev/null 2>&1; then
  echo "Node.js >= 22.0.0 is required but 'node' was not found in PATH." >&2
  exit 1
fi
NODE_MAJOR="$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)"
if [ "$NODE_MAJOR" -lt 22 ]; then
  echo "Node.js >= 22.0.0 is required (found v$(node -v))." >&2
  exit 1
fi

ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"
SRC_DIR="$ROOT_DIR"
TMP_EXTRACT=""
STAGING_DIR="${INSTALL_DIR}.staging.$$"
BACKUP_DIR="${INSTALL_DIR}.backup.$$"
MOVED_EXISTING=0

cleanup() {
  if [ -n "$TMP_EXTRACT" ] && [ -d "$TMP_EXTRACT" ]; then rm -rf "$TMP_EXTRACT"; fi
  if [ -d "$STAGING_DIR" ]; then rm -rf "$STAGING_DIR"; fi
}
rollback() {
  if [ "$MOVED_EXISTING" -eq 1 ] && [ -d "$BACKUP_DIR" ]; then
    rm -rf "$INSTALL_DIR"
    mv "$BACKUP_DIR" "$INSTALL_DIR"
    echo "Install/update failed; rolled back previous installation at $INSTALL_DIR." >&2
  fi
}
trap 'rollback; cleanup' EXIT

if [ -n "$OFFLINE_ZIP" ]; then
  if [ ! -f "$OFFLINE_ZIP" ]; then
    echo "Offline archive not found: $OFFLINE_ZIP" >&2
    exit 1
  fi
  ACTUAL_SHA="$(node -e 'const fs=require("node:fs"),c=require("node:crypto");console.log(c.createHash("sha256").update(fs.readFileSync(process.argv[1])).digest("hex"))' "$OFFLINE_ZIP")"
  if [ -z "$EXPECTED_SHA256" ]; then
    AUTO_SUMS="${SHA256_SUMS:-$(dirname "$OFFLINE_ZIP")/SHA256SUMS.txt}"
    if [ -f "$AUTO_SUMS" ]; then
      BN="$(basename "$OFFLINE_ZIP")"
      EXPECTED_SHA256="$(awk -v f="$BN" '$2==f || $2=="*"f {print tolower($1); exit}' "$AUTO_SUMS")"
    fi
  fi
  if [ -n "$EXPECTED_SHA256" ] && [ "$ACTUAL_SHA" != "$EXPECTED_SHA256" ]; then
    echo "SHA-256 mismatch for $OFFLINE_ZIP: expected=$EXPECTED_SHA256 actual=$ACTUAL_SHA" >&2
    exit 1
  fi

  TMP_EXTRACT="$(mktemp -d)"
  case "$OFFLINE_ZIP" in
    *.tar.gz|*.tgz) tar -xzf "$OFFLINE_ZIP" -C "$TMP_EXTRACT" ;;
    *.zip) unzip -q "$OFFLINE_ZIP" -d "$TMP_EXTRACT" ;;
    *) echo "Unsupported archive format: $OFFLINE_ZIP" >&2; exit 1 ;;
  esac
  if [ -f "$TMP_EXTRACT/apps/daemon/src/cli.mjs" ]; then
    SRC_DIR="$TMP_EXTRACT"
  else
    SRC_DIR="$(find "$TMP_EXTRACT" -maxdepth 2 -name cli.mjs -path '*/apps/daemon/src/cli.mjs' | head -n 1 | xargs dirname | xargs dirname | xargs dirname)"
  fi
fi

if [ ! -f "$SRC_DIR/apps/daemon/src/cli.mjs" ]; then
  echo "Invalid bundle root: missing apps/daemon/src/cli.mjs" >&2
  exit 1
fi

mkdir -p "$STAGING_DIR/node_modules/@magpie-deck" "$BIN_DIR" "$(dirname "$INSTALL_DIR")"
for item in package.json LICENSE THIRD-PARTY-NOTICES.md packages plugins; do
  if [ -e "$SRC_DIR/$item" ]; then
    cp -R "$SRC_DIR/$item" "$STAGING_DIR/$item"
  fi
done
mkdir -p "$STAGING_DIR/apps"
for app in daemon web-cockpit; do
  if [ -d "$SRC_DIR/apps/$app" ]; then
    cp -R "$SRC_DIR/apps/$app" "$STAGING_DIR/apps/$app"
  fi
done
if [ -d "$SRC_DIR/apps/desktop-rust" ]; then
  mkdir -p "$STAGING_DIR/apps/desktop-rust"
  find "$SRC_DIR/apps/desktop-rust" -maxdepth 1 -type f -name 'magpie-deck-stage*' -exec cp {} "$STAGING_DIR/apps/desktop-rust/" \;
fi

node -e '
const fs = require("node:fs");
const path = require("node:path");
const root = process.argv[1];
const scope = path.join(root, "node_modules", "@magpie-deck");
for (const parent of ["packages", "apps", "plugins"]) {
  const pdir = path.join(root, parent);
  if (!fs.existsSync(pdir)) continue;
  for (const ent of fs.readdirSync(pdir, { withFileTypes: true })) {
    if (!ent.isDirectory()) continue;
    const pj = path.join(pdir, ent.name, "package.json");
    if (!fs.existsSync(pj)) continue;
    const meta = JSON.parse(fs.readFileSync(pj, "utf8"));
    if (meta.name && meta.name.startsWith("@magpie-deck/")) {
      const target = path.join(pdir, ent.name);
      const link = path.join(scope, meta.name.slice("@magpie-deck/".length));
      const relTarget = path.relative(scope, target);
      if (!fs.existsSync(link)) fs.symlinkSync(relTarget, link, "dir");
    }
  }
}
' "$STAGING_DIR"

CLI_VERSION="$(node "$STAGING_DIR/apps/daemon/src/cli.mjs" --version)"

if [ -d "$INSTALL_DIR" ]; then
  mv "$INSTALL_DIR" "$BACKUP_DIR"
  MOVED_EXISTING=1
fi

mv "$STAGING_DIR" "$INSTALL_DIR"
MOVED_EXISTING=0
rm -rf "$BACKUP_DIR"

cat > "${BIN_DIR}/magpie-deckd" <<EOF
#!/usr/bin/env sh
exec node "${INSTALL_DIR}/apps/daemon/src/cli.mjs" "\$@"
EOF
chmod +x "${BIN_DIR}/magpie-deckd"
echo "Installed Magpie Deck ($CLI_VERSION, action=$ACTION) to $INSTALL_DIR (user data preserved at $DECK_HOME)"
