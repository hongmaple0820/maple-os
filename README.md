<div align="center">

# Magpie Deck · 鹊枢

**Native Rust + Tauri 2 AI Agent Control Plane, Multi-Pet Companion Stage, Sandboxed Plugin Host & Cross-Device Cockpit (`v2.0.0-rc.0`)**

[English Documentation](.github/README.md) · [简体中文文档](.github/README.zh-CN.md) · [Plugin & PetPack SDK](docs/PLUGIN-SDK.md) · [Static Website](https://hongmaple0820.github.io/magpie-deck/)

</div>

---

## Overview / 项目简介

**Magpie Deck (`v2.0.0-rc.0`)** is a local-first AI agent monitoring, approval, workbench, IM bot, and multi-pet companion platform rebuilt as a **Pure Rust Cargo Workspace (`13` crates) + Tauri 2 native shell + React 18/TypeScript `cockpit-ui` + Flutter mobile + Watch/Band apps**.

> **Boundary Commitment / 边界原则**: Magpie Deck does **not** touch your agent model providers, prompts, or API keys. It observes real local sessions (`TruthState` 7-state model), routes approvals safely with RiskGuard, relays via Tailscale/LAN/IM bots, and renders an Obsidian/Ceramic cockpit + transparent multi-pet desktop stage.

## Architecture / 核心架构 (`v2.0.0-rc.0`)

| Layer | Components | Notes |
|---|---|---|
| **Rust Crates (`crates/*`)** | `magpie-contracts`, `magpie-core`, `magpie-delivery`, `magpie-im`, `magpie-intel`, `magpie-mesh`, `magpie-pets`, `magpie-plugin-host`, `magpie-scanners`, `magpie-truth`, `magpie-usage`, `magpie-wearable`, `magpie-workbench` | 13 modular crates; zero third-party cloud lock-in; Axum HTTP/SSE daemon (`magpie-deckd`) on port `3477` |
| **Desktop & UI (`apps/desktop-tauri`, `apps/cockpit-ui`)** | Tauri 2 native desktop app + React 18 / TypeScript / Vite UI | Overview, Sessions, Quotas, Workbench (PTY + Git Diff), Plugins & PetPacks, IM Bots, Mesh/Devices, Settings |
| **Plugin & Pet Host** | `builtin-crate` · `external-rpc` (`stdio-jsonrpc`) · `asset-pack` (`PetPack v1`) | Sandboxed `<iframe sandbox="allow-scripts">` (`connect-src 'none'`), stripped daemon tokens; see [`docs/PLUGIN-SDK.md`](docs/PLUGIN-SDK.md) |
| **IM Bot Bus (`crates/magpie-im`)** | WeCom / WeChat KF (`/webhook/wecom`), QQ OneBot v11 WS, Bilibili Live Danmaku | Per-chat allowlist via `/bind`, 15-min high-risk approval confirmation breaker, live danmaku isolated to pet theater |
| **Mobile & Wearables (`apps/mobile-flutter`, `apps/wear-*`)** | Flutter mobile app + `wear-vela` / `wear-harmony` / `wear-watchos` | Signed wearable action templates + Tailscale/WireGuard/ZeroTier mesh pairing |

## Quick Build & Verification / 快速构建与验证

```powershell
# 1. Build Cockpit Web UI
cd apps/cockpit-ui
npm install
npm run build

# 2. Run Rust Workspace Tests & Build Release Binaries (Root)
cd ../..
cargo test --workspace
cargo build --release -p magpie-core --bin magpie-deckd
cargo build --release -p magpie-deck

# 3. Run Wear Vela & Compliance Gates
cd apps/wear-vela
node --test test/*.test.mjs
cd ../..
npm run check:honesty
npm run check:compliance
```

## Author, Community & Support / 作者、社群与赞赏

- **Author / 作者**: **鸿枫 (hongmaple)**
- **Official Website / 个人官网**: [https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- **Repository / 项目仓库**: [https://github.com/hongmaple0820/magpie-deck](https://github.com/hongmaple0820/magpie-deck)
- **Commercial Licensing Email / 商业授权邮箱**: `2496155694@qq.com`
- **WeChat / 微信号**: `mapleCx330` · **QQ**: `2496155694`
- **Tech QQ Group / 技术交流 QQ 群**: `628043364`（仅限技术交流；商业授权请走邮箱、官网或联系作者微信/QQ）
- **X (Twitter)**: [https://x.com/hongmaple0820](https://x.com/hongmaple0820)
- **Bilibili / B 站**: [https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)
- **微信公众号**: **鸿枫技术栈** · **知识星球**: **枫琳agent社群**（[https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)）

| 知识星球「枫琳agent社群」 | 微信公众号「鸿枫技术栈」 | 微信赞赏 | 支付宝赞赏 |
| :---: | :---: | :---: | :---: |
| <img src="docs/assets/zsxq.jpg" width="160" alt="枫琳agent社群" /> | <img src="docs/assets/wechat-public.jpg" width="160" alt="鸿枫技术栈" /> | <img src="docs/assets/wxPay.jpg" width="160" alt="微信赞赏" /> | <img src="docs/assets/zfb.jpg" width="160" alt="支付宝赞赏" /> |

## License / 开源协议

See [`LICENSE`](LICENSE) and [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md). Copyright © 鸿枫 (hongmaple).
