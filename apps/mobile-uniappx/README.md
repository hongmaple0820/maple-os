# MapleOS Mobile & MiniProgram (`apps/mobile-uniappx`)

UniApp X (`UVUE` + `UTS`) multi-target client for MapleOS covering **Android App**, **iOS App**, and **WeChat MiniProgram** from a single codebase.

## Architecture

1. **4-Tab Single-Hand Navigation (`pages.json`)**:
   - `pages/cockpit/index.uvue` — Workstation pulse, Dynamic Island HUD capsule, in-app Pet mascot, KPI & pending asks.
   - `pages/rooms/index.uvue` + `chat.uvue` — Multi-device sessions & Orca-style multi-Bot group workspaces (`@Bot`, model override, attachments, voice).
   - `pages/approvals/index.uvue` — Interactive 3-state approval cards (`Tool / Plan / Question`) with monotonic `fenceToken` and biometric guard (`rk >= 2`).
   - `pages/devices/index.uvue` + `pair-scan.uvue` + `terminal.uvue` — Multi-PC topology, `#pair=` QR pairing, non-ADB Android Companion controls, wearable bridge & emergency STOP.
2. **Zero-Trust E2EE Transport (`transport/`)**:
   - Wire-compatible with `crates/magpie-mesh/src/e2ee.rs` and `crates/maple-relay`.
   - 3-tier adaptive routing: `LAN mDNS` -> `Tailscale` -> `E2EE Relay` (`MP-WEIXIN` uses Tier-3 `wss://` Relay directly).
   - Offline `OutboxQueue` with idempotency keys and stale `fenceToken` drop.
3. **3 UTS Native Plugin Shells (`uni_modules/`)**:
   - `maple-companion-native` — Reuses `android-companion-core-release.aar` + `wearable-core.jar` (11 host-agnostic Kotlin classes from `packages/android-companion-core`), iOS ActivityKit/AppIntents shell, honest `UNSUPPORTED_ON_WEIXIN` fallback.
   - `maple-mesh-crypto` — Native TLS pinning WSS + Ed25519 / X25519 / HKDF-SHA256 / AES-256-GCM.
   - `maple-wearable-bridge` — Tier-1 RemoteInput notifications, Tier-2 Xiaomi Vela & Huawei Wear Engine bridges, 4 Morse haptic waveforms, biometric verification.

## Syncing Shared Android AAR

Before building Android in HBuilderX / uni-app x CLI, sync the compiled AAR & wearable JAR from `packages/android-companion-core`:

```bash
node scripts/sync-android-companion-aar.mjs
node apps/mobile-uniappx/scripts/verify-scaffold.mjs
```
