# Magpie Deck Native Stage Shell (`apps/desktop-rust`)

## Architecture

`magpie-deck-stage` is the lightweight native transparent stage shell for **Magpie Deck (`鹊枢`)**:
- **Single transparent window per display** (`tao 0.37` + `wry 0.57` / WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux) hosting `stage.html` (all 4 HUD modes + multi-pet stage + PaperPlane + speech bubbles).
- **Hitbox Click-Through Leasing** (`src/hit_lease.rs`): keeps the overlay click-through (`WS_EX_LAYERED | WS_EX_TRANSPARENT`) by default, lifts click-through only when the cursor enters an interactive `HitRect` or the temporary unlock modifier key is held, and applies a `180ms` leave debounce before restoring click-through.
- **IPC Contract** (`src/ipc.rs`): implements Blueprint §9.2 `StageToRustMsg` and `RustToStageMsg`.
- **Multi-Monitor & DPI Placement** (`src/placement.rs`): logical/physical DPI conversion, `8px` margin clamping, full-work-area stage placement, and OS-level `SingleInstanceGuard`.
- **Focus Shield & Hotkey Slots** (`src/focus_shield.rs`): detects fullscreen apps and `>60 WPM` typing bursts with `8s` quiet recovery backoff, plus `Alt+1..9` / `Alt+Shift+1..9` / `Alt+Ctrl+1..9` decision mapping.
- **3-Tier Window Jump Resolver** (`src/jump.rs`): IDE project title / URI matching, terminal parent-process chain lookup, and remote-node jump guard.

## Build & Test

```bash
cd apps/desktop-rust
cargo test --release
cargo build --release
```

## Headless Self-Tests

The compiled binary supports headless self-tests without requiring an interactive display:

```bash
./target/release/magpie-deck-stage --selftest-ipc
./target/release/magpie-deck-stage --selftest-hitlease
```

## Runtime Flags & Environment

- `--port <u16>`: Local `magpie-deckd` HTTP port (default `3477`).
- `--token <str>`: Local daemon auth token (falls back to `%MAGPIE_DECK_HOME%/daemon.token` or `~/.magpie-deck/daemon.token`).
  - Passed to `stage.html` via URL fragment (`#token=...`) and `window.__MAGPIE_TOKEN__` initialization script — never in URL query strings.
- On Windows, WebView2 user data is stored in `%LOCALAPPDATA%\magpie-deck\webview` via `WEBVIEW2_USER_DATA_FOLDER`.
- Capture hiding uses Win32 `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE`) when `set_hide_from_capture` is enabled.

## Cross-Platform Notes

- **Windows**: Requires Edge WebView2 Runtime and `WebView2Loader.dll` alongside the executable when distributed.
- **macOS**: Uses WKWebView (`NSWindow.setIgnoresMouseEvents:`).
- **Linux**: Uses WebKitGTK (`webkit2gtk-4.1`); tray icon is optional.
