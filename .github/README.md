<div align="center">

# Magpie Deck · 鹊枢 (`v2.0.0 GA`)

**Pure Rust + Tauri 2 Local-First Multi-Agent Control Plane, 4-Mode Desktop HUD, Multi-Pet Companion Stage, IM Bot Bus & Mobile/Wearable Companion**

[简体中文文档](README.zh-CN.md) · [Plugin & PetPack SDK](../docs/PLUGIN-SDK.md) · [Project Website](https://hongmaple0820.github.io/magpie-deck/) · [Releases](https://github.com/hongmaple0820/magpie-deck/releases)

</div>

---

## Core Guarantees (`v2.0.0 GA`)

**Magpie Deck (`v2.0.0`)** is a local-first AI agent monitoring, approval, workbench, IM bot, and multi-pet companion platform built as a **14-crate Rust Cargo Workspace + Tauri 2 native shell + React 19 / TypeScript Obsidian/Ceramic UI + Flutter mobile + Watch/Band companions**:

- **Double-Zero-Interference**: Never reads, mutates, or stores your coding agent model providers, API keys, prompt templates, or gateway routing—cleanly inherits your native Claude Code, Codex, OpenCode, Gemini CLI, Qwen, or DeepSeek Harness login state.
- **7-State Truth Honesty**: Scans **27 client formats** and **108+ agent definitions** (including WSL sync). `source.kind === "mtime"` unconditionally downgrades `phase` to `"unknown"` (`verified = false`); unpriced models preserve `costUsd = null` (`"—"`), and unavailable quotas preserve `null` / `255` sentinel—never fabricating `$0.00` or `0%`.
- **Monotonic Fence & High-Risk Circuit Breaker**: SQLite WAL monotonic `fenceToken` rejects replay/stale decisions with `409 FENCE_CONFLICT`; `rk >= 2` (`high` / `critical`) approvals are blocked from one-tap approve on wearables & IM channels (`403 HIGH_RISK_CIRCUIT_BREAKER`), and group chats plus Bilibili live danmaku are physically isolated from approvals/control.
- **Single-Core Dual-Host Compatibility**: `magpie-deckd` (`127.0.0.1:3478` HTTP/SSE/MCP, `:3479` Pinned-TLS Mesh WSS) bundles into zero-dependency Tauri 2 installers while preserving the `:3477` authenticated reverse-proxy bridge for [`magpie-hud`](https://github.com/hongmaple0820/magpie-deck).

---

## Installation (4 Paths)

1. **Native Installers (Recommended — zero Node.js runtime needed)**:
   - Windows: `Magpie Deck_2.0.0_x64-setup.exe` (NSIS wizard) / `Magpie Deck_2.0.0_x64_en-US.msi`
   - macOS: `Magpie Deck_2.0.0_universal.dmg` · Linux: `.AppImage` / `.deb`
2. **Package Managers**:
   - Windows: `winget install hongmaple.MagpieDeck`
   - macOS: `brew install --cask hongmaple0820/tap/magpie-deck`
3. **Offline Portable Archive**:
   - Download `MagpieDeck-2.0.0-win-x64-portable.zip`, extract, and launch `magpie-deck.exe` (automatically migrates `~/.magpie-agents` settings non-destructively into `~/.magpie-deck/`).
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

- **14 Rust Crates (`crates/*`)**: `magpie-contracts`, `magpie-truth`, `magpie-scanners`, `magpie-delivery`, `magpie-usage`, `magpie-intel`, `magpie-pets` (`PetPack v1`), `magpie-plugin-host` (`stdio-jsonrpc` + `uiSlot` CSP `connect-src 'none'`), `magpie-mesh` (Ed25519 + leaf-pinned TLS `wss://`), `magpie-wearable` (`<512B` frames + 4 Morse waveforms), `magpie-workbench` (lazy `0.0 MB` idle, `portable-pty`, `.magpie-worktrees/*`, hidden Git Ref snapshots), `magpie-im` (WeCom/WeChat KF AES-256-CBC, QQ OneBot v11/Official WS, Bilibili Live Danmaku pet-only + experimental DM), `magpie-core` (`magpie-deckd`).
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
- **Repository**: [https://github.com/hongmaple0820/magpie-deck](https://github.com/hongmaple0820/magpie-deck)
- **Commercial Licensing Email**: `2496155694@qq.com` · **WeChat**: `mapleCx330` · **QQ**: `2496155694`
- **Technical QQ Group**: `628043364` *(technical discussion only; use Email, Website, WeChat, or QQ for commercial licensing)*
- **X (Twitter)**: [https://x.com/hongmaple0820](https://x.com/hongmaple0820) · **Bilibili**: [https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)

See [`../LICENSE`](../LICENSE) and [`../THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md).
