# Magpie Deck Mobile (`apps/mobile-flutter`)

Native Flutter companion app (Android / iOS) for Magpie Deck (`v2.0+`):

- **Pinned-TLS + Ed25519 Mesh Client**: Connects directly over Tailscale / LAN `wss://.../mesh/v1` using QR `#pair=` fragment secrets, SHA-256 leaf X.509 certificate pinning, and anti-downgrade / anti-loopback checks.
- **Biometric High-Risk Gate**: Swipe approve/deny for `low`/`medium` asks; `high`/`critical` (`rk >= 2`) requires inspecting command details and `local_auth` biometric confirmation.
- **Honest OS Background Policy**:
  - **Android**: Foreground Keep-Alive service (`FOREGROUND_SERVICE_TYPE_DATA_SYNC`) + battery optimization exemption helper + Tier-1A high-signal notification mirroring + Tier-1B `NotificationCompat.MessagingStyle` + `RemoteInput` quick replies (`rk >= 2` strips Approve action).
  - **iOS**: Respects iOS background WebSocket suspension honestly — offers either **Zero-Cloud Foreground WSS** (with IM / self-hosted Bark/ntfy alerts while locked) or **Optional Zero-Body Wake Push** via `NotificationServiceExtension` waking and fetching directly over Tailscale WSS without putting code/paths in APNs payloads.
