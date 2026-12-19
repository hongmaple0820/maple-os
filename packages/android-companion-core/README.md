# `android-companion-core`

Shared, host-agnostic Android Library module extracted for MapleOS MVP-1.

- **Zero Flutter / UniApp host coupling**: `MobileHudOverlayService` launches the host app via `packageManager.getLaunchIntentForPackage(packageName)` rather than hardcoding `MainActivity`.
- **Included capabilities (11 Kotlin classes + `:wearable-core`)**:
  - Non-ADB Companion control: `MapleAccessibilityService`, `CompanionAppController`, `CompanionSafetyGate`, `MapleNotificationListener`.
  - Floating HUD Dynamic Island & Mobile Pet Mascot: `MobileHudOverlayService`, `MobilePetMascotView` (< 2 MB native Canvas, zero extra runtime engine).
  - KeepAlive & Wearable bridges: `MagpieKeepAliveService`, `QuickReplyReceiver`, `WearableNotificationBridge`, `VelaInterconnectBridge`, `WearEngineBridge`.
- **Consumers**:
  - `apps/mobile-flutter/android` via Gradle project inclusion (`:android-companion-core`).
  - `apps/mobile-uniappx/uni_modules/maple-companion-native` & `maple-wearable-bridge` via compiled AAR (`android-companion-core-release.aar`).
