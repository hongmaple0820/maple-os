<div align="center">

# Magpie Deck (`v2.0.0-rc.0`)

**Local-First Rust + Tauri 2 AI Agent Control Plane, Multi-Pet Stage, IM Bot Bus & Wearable Companion**

[简体中文文档](README.zh-CN.md) · [Plugin & PetPack SDK](../docs/PLUGIN-SDK.md) · [Project Website](https://hongmaple0820.github.io/magpie-deck/)

</div>

---

## Why Magpie Deck?

Magpie Deck monitors active coding agents across your workstation, collapses noisy tool logs into an evidence-backed **7-state Truth Model**, gates risky commands through **RiskGuard**, connects your phone/watch over **Tailscale / LAN**, routes approvals through **IM channels**, and hosts up to 6 non-overlapping desktop companions — **without ever touching your model API keys or agent configs**.

## v2.0 Architecture Highlights

- **13-Crate Rust Workspace (`crates/*`)**:
  - `magpie-contracts`, `magpie-truth`, `magpie-scanners`, `magpie-usage`, `magpie-intel`, `magpie-workbench`
  - `magpie-pets` (multi-pet repulsion physics, paper-plane collaboration, Focus Shield, `PetPack v1` transparent VP9/HEVC video asset loader)
  - `magpie-plugin-host` (`builtin-crate`, `external-rpc` via `stdio-jsonrpc` with stripped daemon auth env, 3s timeout, and 64 KiB JSONL bound)
  - `magpie-im` (WeCom / WeChat KF callback & AES decrypt, QQ OneBot v11 WebSocket worker, Bilibili Live Danmaku pet-only bridge, DM `/bind` allowlist & high-risk confirmation breaker)
  - `magpie-mesh`, `magpie-wearable`, `magpie-delivery`, `magpie-core` (`magpie-deckd` HTTP/SSE daemon on port `3477`)
- **Tauri 2 Desktop + React Cockpit (`apps/desktop-tauri`, `apps/cockpit-ui`)**:
  - Native Windows/macOS/Linux installers built via GitHub Actions (`release-desktop.yml`)
  - Sandboxed plugin UI slots served with `Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'`
  - Compatible with `magpie-plugin-pack` (`magpie-hud`) zero-degradation `3477` auth reverse proxy
- **Mobile & Wearables (`apps/mobile-flutter`, `apps/wear-vela`, `apps/wear-harmony`, `apps/wear-watchos`)**:
  - Flutter companion client + wearable action templates

## Build & Verify from Source

Prerequisites: **Rust (stable)**, **Node.js >= 22**, **Tauri 2 OS dependencies** (WebView2 on Windows).

```powershell
# Build frontend assets required by Tauri bundle
cd apps/cockpit-ui
npm install
npm run build

# Return to repo root: run workspace tests & compile release binaries
cd ../..
cargo test --workspace
cargo build --release -p magpie-core --bin magpie-deckd
cargo build --release -p magpie-deck

# Verify wear-vela tests and repository compliance/honesty gates
cd apps/wear-vela
node --test test/*.test.mjs
cd ../..
npm run check:honesty
npm run check:compliance
```

## Documentation

- [Plugin & PetPack SDK (`v2.0`)](../docs/PLUGIN-SDK.md)
- [Architecture Master Plan](../docs/magpie-deck-v2-master-plan.md)
- [Contribution Guide](../CONTRIBUTING.md)

## Author, Community & Commercial Licensing

- **Author**: **鸿枫 (hongmaple)**
- **Official Website**: [https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- **Repository**: [https://github.com/hongmaple0820/magpie-deck](https://github.com/hongmaple0820/magpie-deck)
- **Commercial Licensing Email**: `2496155694@qq.com`
- **WeChat**: `mapleCx330` · **QQ**: `2496155694`
- **Technical QQ Group**: `628043364` *(technical discussion only; contact Email, Website, WeChat, or QQ for commercial licensing)*
- **X (Twitter)**: [https://x.com/hongmaple0820](https://x.com/hongmaple0820)
- **Bilibili**: [https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)
- **WeChat Official Account**: **鸿枫技术栈** · **Knowledge Planet**: **枫琳agent社群** ([https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq))

| 枫琳agent社群 (Knowledge Planet) | 鸿枫技术栈 (WeChat OA) | WeChat Pay | Alipay |
| :---: | :---: | :---: | :---: |
| <img src="../docs/assets/zsxq.jpg" width="160" alt="枫琳agent社群" /> | <img src="../docs/assets/wechat-public.jpg" width="160" alt="鸿枫技术栈" /> | <img src="../docs/assets/wxPay.jpg" width="160" alt="WeChat Pay" /> | <img src="../docs/assets/zfb.jpg" width="160" alt="Alipay" /> |

## License

Copyright © 鸿枫 (hongmaple). See [`../LICENSE`](../LICENSE) and [`../THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md).
