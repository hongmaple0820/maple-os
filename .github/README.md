<h1 align="center">Magpie Deck (鹊枢) · <code>magpie-deck</code></h1>

<p align="center">Cross-device multi-agent real-time command deck, floating desktop HUD, multi-pet stage &amp; zero-interference microkernel daemon (Node.js &gt;= 22 ESM)</p>

<p align="center">
  <strong><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a></strong> · <strong><a href="https://hongmaple0820.github.io/magpie-deck/">Live Docs Website</a></strong> · <strong><a href="../CONTRIBUTING.md">Contributing</a></strong>
</p>

> \[ **Free for noncommercial use** \] · \[ **Derivative works allowed** \] · \[ **Attribution & upstream link required** \] · \[ **Commercial use: contact the author for a paid license — [2496155694@qq.com](mailto:2496155694@qq.com)** \] · [Full license](../LICENSE)

<p align="center">
  <a href="https://github.com/hongmaple0820/magpie-deck/actions/workflows/ci.yml"><img src="https://github.com/hongmaple0820/magpie-deck/actions/workflows/ci.yml/badge.svg" alt="CI"/></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/License-Community%20v1.0%20(Noncommercial)-10b981.svg" alt="License"/></a>
  <a href="https://nodejs.org/"><img src="https://img.shields.io/badge/Node.js-%3E%3D22-339933.svg" alt="Node.js"/></a>
  <a href="https://hongmaple0820.github.io/magpie-deck/"><img src="https://img.shields.io/badge/Website-GitHub%20Pages-6366f1.svg" alt="Docs Website"/></a>
  <a href="../CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-f59e0b.svg" alt="PRs Welcome"/></a>
</p>

**Magpie Deck (`鹊枢`)** unifies fragmented AI coding sessions across multiple PCs and CLI/IDE agents (Claude Code, Codex, DeepSeek Harness, Antigravity, OpenCode, Cursor, and Magpie) into one low-distraction, falsifiable, high-responsiveness control plane — **without ever touching or managing any Agent's model provider, API key, prompt template, or gateway route**.

---

## Core Design Principles

1. **Truth Honesty Invariant (Falsifiable Telemetry)**:
   - Every session row MUST declare `source.kind` (`events` | `tap` | `registry` | `transcript` | `mtime` | `none`).
   - File `mtime` can **never** claim `running` or `waiting` — `source.kind === "mtime"` forces `phase === "unknown"`.
   - Non-`mtime`/`none` `unknown` sessions must provide a closed-set machine code (`no-truth-source`, `no-evidence`, `unread`, `tap-mismatch`, `decode:<reason>`, `seq-gap:<detail>`).
   - Unpriced usage records keep `costUsd: null` and `costQuality: "unknown"` (never fabricated `$0.00`), and missing quota percentages stay `"unknown"` (never `0%`).
2. **Dual Non-Interference Rule**: Strictly zero reading, modifying, or hosting of Agent model providers, API keys, prompt templates, or gateway routing.
3. **Approval Fence & High-Risk Circuit Breaker**:
   - Monotonically increasing `fenceToken` per approval ask; stale, replayed, or expired approvals atomically fail with HTTP `409 FENCE_CONFLICT`.
   - Wearable (`vela`, `harmony`, `watchos`, `wear-notify`) and IM (`wecom`, `wechat-kf`, `qq-official`, `qq-onebot`, `bilibili-dm`, `bilibili-danmaku`) surfaces **cannot** one-tap approve `high` or `critical` risk commands (`403 HIGH_RISK_CIRCUIT_BREAKER`, only `deny` permitted).
4. **Zero-Config P2P Mesh & Anti-Downgrade Security**:
   - Ed25519 host identity (`environmentId`), Tailscale / mDNS / tunnel discovery, pairing tokens placed strictly in URL fragments (`#pair=...`), and mandatory `https://` / `wss://` non-loopback remote routes.
5. **Strict AGPL-3.0 Clean-Room Isolation**: Zero code, prompts, frameworks, or assets copied from `Coopanion` or `wechat-download-api` (see [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md)).

---

## Monorepo Architecture (M0–M5 Complete: 19 Workspace Packages + Rust Native Stage)

| Package | Name | Role |
| --- | --- | --- |
| `packages/contracts` | `@magpie-deck/contracts` | Enums, pure validators (Session / Ask / Manifest / Lock / MeshPeer / `< 512B` WearableFrame / `PetPackV1` / Stage IPC), 10 MCP tool contracts, SQLite DDL |
| `packages/i18n` | `@magpie-deck/i18n` | Native `en` / `zh` dictionaries, interpolation formatter, wearable compact summaries & IM approval cards |
| `packages/plugin-sdk` | `@magpie-deck/plugin-sdk` | `definePlugin`, permission validation (`network:outbound` + `allowedHosts`), capability proxy, `createTestHostStub` |
| `packages/core` | `@magpie-deck/core` | `node:sqlite` WAL 5-table storage, `RingBuffer`, `TruthEngine`, `ApprovalGate`, `UsageLedger`, `MeshNode`, `PluginHost` |
| `packages/client-runtime` | `@magpie-deck/client-runtime` | Cross-device P2P multi-node delta store, `parsePairingUrl`, Ed25519 challenge auth & anti-downgrade routing |
| `packages/pet-engine` | `@magpie-deck/pet-engine` | Multi-pet stage choreography, 1D repulsion & zero-overlap bubble solver, PaperPlane trajectories, zero-LLM `DialogueDirector` (60+ scripts) |
| `apps/daemon` | `@magpie-deck/daemon` | `magpie-deckd` daemon, atomic `daemon.lock`, IPC/Mesh auth, HTTP+SSE, Workbench/Wearable/IM & 10 MCP endpoints |
| `apps/desktop-rust` | `magpie-deck-stage` (Rust) | `tao`/`wry`/WebView2 per-monitor transparent stage, hitbox click-through lease, `Alt+1..9` zero-focus hotkeys, OBS stealth |
| `apps/web-cockpit` | `@magpie-deck/web-cockpit` | HUD 4 modes (Bar/Notch/Orb/Dock), Multi-Pet/OBS theater, 3D Thermal Receipt 2.0, lazy T3 workbench & sandbox host |
| `apps/mobile` | `@magpie-deck/mobile` | React Native (New Arch + Nitro) multi-node app, high-risk biometric confirmation, PTY quickbar & Android/iOS watch bridges |
| `apps/wear-vela` / `wear-harmony` / `wear-watchos` | `@magpie-deck/wear-*` | Xiaomi Vela `192×490` OLED, Huawei Wear Engine (w/ Tier 1 fallback), Apple Watch companion |
| `plugins/builtin-hud-stage` | `@magpie-deck/plugin-hud-stage` | HUD 4 modes, multi-pet physics, Focus Shield & Away Handover Receipt 2.0 |
| `plugins/builtin-t3-workbench` | `@magpie-deck/plugin-t3-workbench` | Lazy-loaded T3 workbench: file tree, chunked diffs, hidden Git ref checkpoints, isolated worktrees & 2 MiB PTY |
| `plugins/builtin-wearable-bridge` | `@magpie-deck/plugin-wearable-bridge` | 4-waveform haptic vocabulary, `&lt; 512B` frame codec, `rk &gt;= 2` circuit breaker & Tier 1 MessagingStyle / AVRCP bridge |
| `plugins/builtin-im-bus` | `@magpie-deck/plugin-im-bus` | WeCom/WeChat KF + gateway bridge, QQ Official/OneBot v11, Bilibili DM & sanitized live danmaku theater (SQLite allowlist + group isolation) |
| `plugins/builtin-agent-scanners` | `@magpie-deck/plugin-agent-scanners` | Read-only 29 Coding Agent discovery catalog & incremental cursor scanner (zero provider config touch, `mtime =&gt; unknown`) |
| `plugins/builtin-intel-radar` | `@magpie-deck/plugin-intel-radar` | Offline reset consensus radar, immutable event-time price book, bilingual AI briefing & free token deals |
| `plugins/example-community-sandbox` | `@magpie-deck/plugin-example-sandbox` | Child-process `community-sandbox` reference plugin (`<=64KB` UI panel slot & crash immunity) |

---

## Install & Quick Start

> **Requirements**: Node.js `>= 22.0.0` (built-in `node:sqlite`, pure ESM, zero third-party npm runtime dependencies); optional Rust/Cargo (`1.94.1` verified) for building `apps/desktop-rust`.  
> **Delivery Status (M0–M5 Complete)**: All 19 workspace packages, Rust native stage shell, `magpie-hud` thin bridge, and compliance/honesty/soak verification gates are implemented and passing; npm publication and prebuilt Release offline bundles follow upon the first tagged release.

### 1. `npx` Zero-Install

```bash
# Once published to npm:
npx -y @magpie-deck/daemon

# Or directly from GitHub during M0 preview:
npx -y github:hongmaple0820/magpie-deck
```

### 2. Global `npm install -g`

```bash
# Once published to npm:
npm install -g @magpie-deck/daemon
magpie-deckd

# Or install globally from GitHub:
npm install -g github:hongmaple0820/magpie-deck
```

### 3. GitHub Releases Offline ZIP + Script Install

Download the release ZIP bundle and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/hongmaple0820/magpie-deck/releases), extract offline, and run the platform installer script:

```powershell
# Windows (PowerShell)
.\install.ps1 -OfflineZip .\magpie-deck-win32-x64.zip
```

```bash
# macOS / Linux (Bash)
./install.sh --offline-zip ./magpie-deck-linux-x64.tar.gz
```

### 4. Build & Verify from Source (Available Now in M0)

```bash
git clone https://github.com/hongmaple0820/magpie-deck.git
cd magpie-deck
npm install

# Run full workspace unit & integration tests
npm test

# Run honesty, compliance, handshake smoke, and compressed soak gates
npm run check:honesty
npm run check:compliance
npm run smoke:handshake
npm run soak:test

# Local live demo, native mobile/wearable builds & dual-track offline release verification
npm run dev:demo
npm run build:vela        # also supports build:android / build:harmony
npm run release:test
npm run release:dry
```

> Full dual-track release & offline install documentation: [docs/RELEASE.md](../docs/RELEASE.md) (`.\release.ps1` / `.\release.cmd` / `./release.sh`).

---

## Contributing

Contributions are warmly welcomed! Please read [CONTRIBUTING.md](../CONTRIBUTING.md) ([简体中文贡献指南](../CONTRIBUTING.zh-CN.md)) and use the [Pull Request Template](./PULL_REQUEST_TEMPLATE.md) (which includes the mandatory AGPL-3.0 clean-room checklist).

---

## License

> **Free for noncommercial use · Derivative works allowed · Attribution & upstream notice required · Commercial use requires a paid license from the author**

Copyright (c) 2026 鸿枫 (hongmaple). Licensed under the **[Magpie Deck Community License v1.0](../LICENSE)** (Part I: PolyForm Noncommercial License 1.0.0 + Part II: Additional Terms).

### Required Attribution Notice

```text
This project is a derivative of Magpie Deck (鹊枢)
Original author: 鸿枫 / hongmaple
Upstream repository: https://github.com/hongmaple0820/magpie-deck
Licensed under the Magpie Deck Community License v1.0 — see the LICENSE file
```

### Commercial Licensing

**Any commercial use requires the author's prior written authorization and a paid license fee.**

- Email: **[2496155694@qq.com](mailto:2496155694@qq.com)** (subject: `"Magpie Deck Commercial License"`)
- WeChat: **`mapleCx330`**
- QQ: **`2496155694`**
- Author Website: **[https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)**
- Project Website: **[https://hongmaple0820.github.io/magpie-deck/](https://hongmaple0820.github.io/magpie-deck/)**

---

## Knowledge Planet Community (`枫琳agent社群`)

Join **枫琳agent社群** (Owner: **夏韵鸿枫 / 鸿枫**, **¥99/year**) to grow alongside serious AI coding developers:

- **Exclusive skill packs & config templates**
- **Deep real-world case study breakdowns**
- **1v1 Q&A with community experts**
- **Early access to new features**

> 📌 Join Knowledge Planet: **[https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)**  
> **Important boundary**: Knowledge Planet (`枫琳agent社群`) is a personal/developer learning community and is **NOT** equivalent to a commercial license. For commercial licensing, contact the author separately via email or the website.

<p align="center">
  <img src="../docs/assets/zsxq.jpg" alt="Knowledge Planet — 枫琳agent社群" width="220" />
</p>

---

## Author & Voluntary Sponsorship

If Magpie Deck (`鹊枢`) saves you time across your desktop, mobile, wearable, and IM workflows, voluntary sponsorship is warmly appreciated.

> **Sponsorship is completely voluntary and does not affect any noncommercial rights granted by the license.**

<p align="center">
  <img src="../docs/assets/wxPay.jpg" alt="Sponsor via WeChat Pay" width="220" />
  &nbsp;&nbsp;&nbsp;&nbsp;
  <img src="../docs/assets/zfb.jpg" alt="Sponsor via Alipay" width="220" />
</p>

**Author & Community Contacts:**

| Channel | Details |
| --- | --- |
| Author | **鸿枫 / hongmaple** |
| Author Website | [https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/) |
| Commercial Email | [2496155694@qq.com](mailto:2496155694@qq.com) |
| WeChat | `mapleCx330` (author direct contact & commercial licensing) |
| QQ | `2496155694` (author direct contact & commercial licensing) |
| QQ Group | `628043364` (technical discussion only; **for commercial licensing use email, website, or author WeChat/QQ**) |
| Knowledge Planet | [https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq) (`枫琳agent社群`, ¥99/year) |
| GitHub Upstream | [https://github.com/hongmaple0820/magpie-deck](https://github.com/hongmaple0820/magpie-deck) |
