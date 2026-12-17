<div align="center">

# MapleOS (`v3.0.0-rc.1`)

**Pure Rust + Tauri 2 Local-First Cross-Device Multi-Agent Workstation, Native MCP Gateway, SCALE Workflows, Multi-Pet Offline Voice Center, IM Bot Bus & Non-ADB Android Companion**

[简体中文文档](README.zh-CN.md) · [Plugin & PetPack SDK](../docs/PLUGIN-SDK.md) · [Project Website](https://hongmaple0820.github.io/maple-os/) · [Releases](https://github.com/hongmaple0820/maple-os/releases)

</div>

> **v3.0 Architecture & License Transition**: Starting from `v3.0.0-rc.1` / `v3.0.0`, the `main` branch hosts the new **MapleOS cross-device local-first workstation mainline** (built on the `magpie-*` Rust microkernel with zero-breaking compatibility for `~/.magpie-deck`) under **MapleOS Community License v1.0** (PolyForm Noncommercial 1.0.0 + Additional Terms). Legacy server-architecture releases `v2.2.0` and earlier remain preserved on `legacy/v2.2-server` and historical tags `v0.1.0`–`v2.2.0`.

---

## Core Guarantees (`v3.0.0-rc.1`)

**MapleOS (`v3.0.0-rc.1`)** is a local-first AI agent monitoring, approval, workflow governance, IM bot, offline voice, and multi-pet companion workstation built as a **15-crate Rust Cargo Workspace + Tauri 2 native shell + React 19 / TypeScript Obsidian/Ceramic UI + Flutter & Kotlin Android Companion + Watch/Band companions**:

- **Double-Zero-Interference**: Never reads, mutates, or stores your coding agent model providers, API keys, prompt templates, or gateway routing—cleanly inherits your native Claude Code, Codex, OpenCode, Gemini CLI, Qwen, or DeepSeek Harness login state.
- **7-State Truth Honesty**: Scans **27 client formats** and **108+ agent definitions** (including WSL sync). `source.kind === "mtime"` unconditionally downgrades `phase` to `"unknown"` (`verified = false`); unpriced models preserve `costUsd = null` (`"—"`), and unavailable quotas preserve `null` / `255` sentinel—never fabricating `$0.00` or `0%`.
- **Native MCP Gateway, 6 Built-In Skills & SCALE Workflows**: Built-in Streamable HTTP `POST /mcp` (4-tier permission ceiling + workspace/secret isolation), 6 atomic-installable companion `SKILL.md` guides, and 5 SCALE-governed workflows with evidence ledger.
- **Monotonic Fence, High-Risk Breaker & Android Companion**: SQLite WAL monotonic `fenceToken` rejects replay/stale decisions with `409 FENCE_CONFLICT`; `rk >= 2` approvals are blocked from one-tap approve on wearables & WeCom/Feishu/DingTalk/QQ IM channels (`403 HIGH_RISK_CIRCUIT_BREAKER`); non-ADB Android Companion enforces `CompanionSafetyGate` explicit consent and renders a native Canvas floating pet mascot overlay.
- **Single-Core Dual-Host Compatibility**: `magpie-deckd` (`127.0.0.1:3478` HTTP/SSE/MCP, `:3479` Pinned-TLS Mesh WSS) bundles into zero-dependency Tauri 2 installers while preserving the `:3477` authenticated reverse-proxy bridge for [`magpie-hud`](https://github.com/hongmaple0820/maple-os).

---

## Installation (4 Paths)

1. **Native Installers (Recommended — zero Node.js runtime needed)**:
   - Windows: `MapleOS_3.0.0-rc.1_x64-setup.exe` (NSIS wizard) / `MapleOS_3.0.0-rc.1_x64_en-US.msi`
   - macOS: `MapleOS_3.0.0-rc.1_universal.dmg` · Linux: `.AppImage` / `.deb`
   - Android: `MapleOS-3.0.0-rc.1-android-universal.apk`
2. **Package Managers**:
   - Windows: `winget install hongmaple.MapleOS`
   - macOS: `brew install --cask hongmaple0820/tap/maple-os`
3. **Offline Portable Archive**:
   - Download `MapleOS-v3.0.0-rc.1-win-x64-portable.zip`, extract, and launch `magpie-deck.exe` (automatically migrates `~/.magpie-agents` settings non-destructively into `~/.magpie-deck/`).
4. **Build & Verify from Source** (`Rust stable` + `Node.js >= 22` + `Tauri 2 OS deps`):

```powershell
npm --prefix apps/cockpit-ui ci && npm --prefix apps/cockpit-ui run build
cargo test --workspace
cargo build --release -p magpie-core --bin magpie-deckd
npx --prefix apps/cockpit-ui tauri build

npm run check:honesty
npm run check:compliance
node --test packages/plugin-sdk/test/sdk.test.mjs
node --test apps/wear-vela/test/protocol.test.mjs
```

---

## Architecture Matrix

- **15 Rust Crates (`crates/*`)**: `magpie-contracts`, `magpie-truth`, `magpie-scanners`, `magpie-delivery`, `magpie-usage`, `magpie-intel`, `magpie-pets` (`PetPack v1`), `magpie-plugin-host` (`stdio-jsonrpc` + `uiSlot` CSP `connect-src 'none'`), `magpie-mesh` (Ed25519 + leaf-pinned TLS `wss://`), `magpie-wearable` (`<512B` frames + 4 Morse waveforms), `magpie-workbench` (lazy `0.0 MB` idle, `portable-pty`, `.magpie-worktrees/*`, hidden Git Ref snapshots), `magpie-im` (WeCom/WeChat KF AES-256-CBC, Feishu Event v2, DingTalk HMAC-SHA256, QQ OneBot v11/Official WS, Bilibili Live Danmaku pet-only), `magpie-orchestrator`, `magpie-core` (`magpie-deckd` with Native MCP Gateway, 6 Skills, SCALE Workflows & Local Whisper/Piper Voice).
- **Desktop & SDK (`apps/desktop-tauri`, `apps/cockpit-ui`, `packages/plugin-sdk`)**: Dual compact click-through windows (`hud` + `0 fps` `pet-strip`), 8-tab Obsidian/Ceramic Cockpit + 3D Thermal Handover Receipt 2.0, `@magpie-deck/plugin-sdk`.
- **Mobile & Wearables (`apps/mobile-flutter`, `apps/wear-vela`, `apps/wear-harmony`, `apps/wear-watchos`)**: Multi-PC Flutter client with remote PTY relay, Android KeepAlive + Tier-1A/1B `MessagingStyle` + Tier-2 flagship wrist companions.

---

## Knowledge Planet: 枫琳agent社群

Join **「枫琳agent社群」** (hosted by **夏韵鸿枫 / 鸿枫**, **¥99/year**):
- **Exclusive skill packs & config templates**
- **Deep real-world case study breakdowns**
- **1v1 Q&A with community experts**
- **Early access to new features**

Direct link: [https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq) *(Note: personal technical learning community; separate from commercial software licensing.)*

<p align="center">
  <img src="../docs/assets/zsxq.jpg" width="220" alt="枫琳agent社群 Knowledge Planet" />
</p>

---

## Voluntary Support, Author & Commercial Licensing

| 鸿枫技术栈 (WeChat OA) | WeChat Pay | Alipay |
| :---: | :---: | :---: |
| <img src="../docs/assets/wechat-public.jpg" width="200" alt="鸿枫技术栈" /> | <img src="../docs/assets/wxPay.jpg" width="200" alt="WeChat Pay" /> | <img src="../docs/assets/zfb.jpg" width="200" alt="Alipay" /> |

- **Author**: **鸿枫 (hongmaple)** · `Copyright (c) 2026 鸿枫 (hongmaple)`
- **Website**: [https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- **Repository**: [https://github.com/hongmaple0820/maple-os](https://github.com/hongmaple0820/maple-os)
- **Commercial Licensing Email**: `2496155694@qq.com` · **WeChat**: `mapleCx330` · **QQ**: `2496155694`
- **Technical QQ Group**: `628043364` *(technical discussion only; use Email, Website, WeChat, or QQ for commercial licensing)*
- **X (Twitter)**: [https://x.com/hongmaple0820](https://x.com/hongmaple0820) · **Bilibili**: [https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)

See [`../LICENSE`](../LICENSE) and [`../THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md).
