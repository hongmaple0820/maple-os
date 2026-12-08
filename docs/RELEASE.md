# Magpie Deck (鹊枢) Dual-Track Release & Offline Distribution Guide

> Applies to `v0.1.0+` · Covers npm Track A (`@magpie-deck/daemon`), GitHub Releases Track B (4-platform Rust stage + zero-network offline bundles), and Android / HarmonyOS / Xiaomi Vela / Apple iOS+watchOS artifacts.

## 1. Dual-Track Release Architecture

- **Track A (Lightweight npm)**: Runs `npm test`, `npm run check:honesty`, `npm run check:compliance`, packs `@magpie-deck/daemon` (`< 1 MB`, zero `.exe`/`.dll`), and authenticates via `npm login --auth-type=web`.
- **Track B (GitHub Cloud 4-Platform + Offline Bundles)**: Pushes `main` and `deck-v<ver>` tag to trigger [`.github/workflows/release.yml`](../.github/workflows/release.yml), building Rust stage binaries for Windows x64, macOS arm64/x64, and Linux x64, assembling offline bundles via [`scripts/pack-offline.mjs`](../scripts/pack-offline.mjs), and generating `SHA256SUMS.txt`.

## 2. Quick Commands (Any Working Directory)

```powershell
# Full dry-run validation
.\release.ps1 -Mode split -DryRun -AllowDirty

# Local test + offline pack check only (no push, no npm publish)
.\release.ps1 -Mode pack -AllowDirty

# Sync all package/manifest versions (packages/*, Cargo.toml, Android, Vela, Harmony)
node scripts/release.mjs --mode pack --version 0.1.1 --allow-dirty
```

On Windows, [`scripts/release.mjs`](../scripts/release.mjs) automatically inherits the active Windows Internet Settings proxy (`HTTP_PROXY` / `HTTPS_PROXY`) if not explicitly set, and retries `gh` operations with backoff.

## 3. Zero-Network Offline Installation & Atomic Upgrade

Download the archive for your OS and `SHA256SUMS.txt` from GitHub Releases and run:

- **Windows**: `.\install.ps1 -OfflineZip .\magpie-deck-v0.1.0-win32-x64.zip`
- **macOS / Linux**: `./install.sh --offline-zip ./magpie-deck-v0.1.0-darwin-arm64.tar.gz`

Key lifecycle guarantees:
- **SHA-256 verification**: auto-detects sibling `SHA256SUMS.txt` (or pass `-ExpectedSha256` / `-Sha256Sums`) and aborts before modifying any installed files on mismatch.
- **Atomic staging & rollback**: stages into a temporary sibling directory, creates workspace links, verifies `magpie-deckd --version`, stops only scoped processes inside `$InstallDir`, swaps atomically, and rolls back automatically if any step fails.
- **Health doctor (`status`)**: `.\install.ps1 -Action status` (or `./install.sh --action status`) inspects installed CLI version, shims, Rust binary, and live `daemon.lock` PID.
- **Safe uninstall**: `.\uninstall.ps1` / `./uninstall.sh` removes only program binaries and preserves `~/.magpie-deck` (`MAGPIE_DECK_HOME`) settings and SQLite ledgers unless `-PurgeData` / `--purge-data` is passed.

## 4. Mobile & Wearable Native Builds

- **Android APK + Unit Tests**: `npm run build:android` (uses JDK 17 + Gradle 8.7 + Android SDK 35 in `apps/mobile/android/`)
- **Huawei HarmonyOS HAP**: `npm run build:harmony` (uses DevEco Studio `hvigorw assembleHap` in `apps/wear-harmony/`)
- **Xiaomi Vela `.rpk`**: `npm run build:vela` (validates OLED `#000000` + `rk>=2` guard and builds `apps/wear-vela/dist/*.rpk`)
- **Apple iOS / watchOS**: SwiftPM core package in `apps/wear-watchos/Package.swift` + XcodeGen specification in `apps/mobile/ios/project.yml` (verified on `macos-15` via `.github/workflows/mobile-wear.yml`).
