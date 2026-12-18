<div align="center">

# MapleOS（v3.0.0）

**纯 Rust 微内核 + Tauri 2 原生跨端 AI Agent 实时指挥工作站、原生 MCP 网关、SCALE 工作流治理、多桌宠离线语音中心、IM 机器人总线与 Android 非 ADB 伴侣**

[English README](.github/README.md) · [插件与桌宠 SDK](docs/PLUGIN-SDK.md) · [官方静态主页](https://hongmaple0820.github.io/maple-os/) · [GitHub Releases](https://github.com/hongmaple0820/maple-os/releases)

</div>

> **v3.0 架构与许可分界说明**：自 `v3.0.0-rc.1` / `v3.0.0` 起，`main` 分支承载全新 **MapleOS 跨端本地优先工作站主线**（融合原 Magpie Deck / 鹊枢微内核架构，内部 `magpie-*` Crate、二进制与 `~/.magpie-deck` 数据目录保持零破坏兼容），并采用 **MapleOS Community License v1.0**（PolyForm Noncommercial 1.0.0 + 附加条款）。`v2.2.0` 及之前的旧版服务端架构与原 MIT 文档完整归档保留于 `legacy/v2.2-server` 分支及历史标签 `v0.1.0`–`v2.2.0`。

---

## 核心特性与工程红线（v3.0.0）

**MapleOS（`v3.0.0`）** 是一款本地优先、全栈模块化的跨端 AI Agent 工作站操作系统，基于 **15 个 Rust Cargo Crate + Tauri 2 原生壳 + React 19 / TypeScript Obsidian/Ceramic 驾驶舱 + Flutter & Kotlin 原生 Android 伴侣 + 手环/手表微端**：

- **双零干涉原则**：绝不读取、写入、修改或托管任何外部编码 Agent 的模型供应商、API Key、Prompt 模板或网关路由，原样继承你本机的 Claude Code / Codex / OpenCode / Gemini CLI / Qwen / DeepSeek Harness 登录环境。
- **7 态真相诚实性**：`27` 类扫描器 + `108+` Agent 注册表（含 WSL 动态同步）；`source.kind === "mtime"` 强制降级为 `unknown`（`verified = false`）；未收录价格表模型保留 `costUsd = null`（展示 `—`），缺失额度保持 `—` / `255` 哨兵值，绝不伪造 `$0.00` 或 `0%`。
- **原生 MCP 网关 + 6 份配套 Skills + SCALE 工作流治理**：内置 Streamable HTTP `POST /mcp`（4 级权限与上限钳制、目录与密钥物理隔离）、6 份标准外部 Agent `SKILL.md` 一键原子安装，以及 SCALE Engine 驱动的 5 大内置工作流与证据账本。
- **单调栅栏锁 + 高危熔断 + Android 非 ADB 伴侣**：全端共用 `SQLite WAL` 单调自增 `fenceToken`（冲突返回 `409 FENCE_CONFLICT`）；`rk >= 2` 指令在手环/手表与企微/飞书/钉钉/QQ IM 渠道物理禁止一键放行（`403 HIGH_RISK_CIRCUIT_BREAKER`）；Android 伴侣内置 `CompanionSafetyGate` 显式授权控机与原生 Canvas 悬浮桌宠浮层。
- **独立多桌宠运行中心 + 本地离线 Whisper/Piper 语音**：支持多宠 Agent/会话/模型/音色绑定、全局 `Ctrl+Alt+V` 语音唤醒、16kHz WAV + 客户端 VAD 自动断句，以及本地离线 `whisper-cli` / `piper` 与 OpenAI 兼容 STT/TTS 引擎。
- **单核双栖零割裂**：本地守护进程 `magpie-deckd`（HTTP `:3478` / Pinned-TLS Mesh `:3479`）随桌面端安装包开箱即用，同时保持与 [`magpie-hud`](https://github.com/hongmaple0820/maple-os) `:3477` 鉴权反代的同源兼容。

---

## 全架构模块矩阵（15 Rust Crates + 多端应用）

| 层级 | 组件路径 | 核心能力 |
| :--- | :--- | :--- |
| **契约与真相** | `crates/magpie-contracts` · `crates/magpie-truth` | `TruthState` / `ApprovalAsk` / `PluginManifest v2` / `PetPack v1` / TLS `ws`/`https` 契约与各家事件折叠 |
| **扫描 / 投递 / 账簿** | `crates/magpie-scanners` · `crates/magpie-delivery` · `crates/magpie-usage` · `crates/magpie-intel` | 27 类本地扫描、108+ Agent 发现、真实投递写入、事件级成本快照（含 `—` 未定价诚实标记）与重置雷达 |
| **桌宠与外部插件宿主** | `crates/magpie-pets` · `crates/magpie-plugin-host` · `packages/plugin-sdk` | 6 只同台桌宠（1D 斥力、纸飞机交接、Focus Shield）、`PetPack v1` 透明视频包、`stdio-jsonrpc` 子进程（剥离敏感 Token）与 `connect-src 'none'` 沙箱 UI 槽 |
| **跨端网格与穿戴** | `crates/magpie-mesh` · `crates/magpie-wearable` | Ed25519 挑战认证 + 证书指纹 Pinned-TLS `wss://`（Tailscale/LAN）、`#pair=` 二维码、`<512B` 穿戴同步帧与 4 种摩斯震动节律 |
| **按需工作台与 IM 总线** | `crates/magpie-workbench` · `crates/magpie-im` | 激活前 `0.0 MB` 内存占用：`portable-pty`（`2 MiB` 环形缓冲）、Worktree 隔离、隐藏 Ref 无污染快照；企微/微信客服 AES-256-CBC、飞书 Event v2、钉钉 HMAC-SHA256、QQ OneBot v11/官方 WS、B 站弹幕舞台 |
| **桌面 / 移动 / 穿戴端** | `apps/desktop-tauri` · `apps/cockpit-ui` · `apps/mobile-flutter` · `apps/wear-{vela,harmony,watchos}` | Tauri 2 NSIS/MSI/DMG/AppImage 安装包、React 19 四大工作空间驾驶舱、双紧凑透明窗（HUD + 桌宠带）、Flutter + Kotlin Android 非 ADB 伴侣与悬浮桌宠、腕端微应用 |

---

## 4 种安装与运行方式

### 1. 原生桌面安装包（推荐 · 零 Node.js 依赖）

前往 [GitHub Releases](https://github.com/hongmaple0820/maple-os/releases) 下载对应平台安装器：
- **Windows**：`MapleOS_3.0.0_x64-setup.exe`（NSIS 向导，支持中英文、系统“应用和功能”卸载）或 `MapleOS_3.0.0_x64_en-US.msi`
- **macOS**：`MapleOS_3.0.0_aarch64.dmg`（Apple Silicon） / `MapleOS_3.0.0_x64.dmg`（Intel）
- **Linux**：`MapleOS_3.0.0_amd64.AppImage` / `MapleOS_3.0.0_amd64.deb`
- **Android**：`MapleOS-3.0.0-android-universal.apk`（含悬浮桌宠与非 ADB Companion Agent）

### 2. 包管理器安装

```powershell
# Windows (winget)
winget install hongmaple.MapleOS

# macOS (Homebrew)
brew install --cask hongmaple0820/tap/maple-os
```

### 3. 离线便携包（`.zip`）

从 Releases 下载 `MapleOS-v3.0.0-win-x64-portable.zip` 解压，直接运行 `magpie-deck.exe`（内置 `magpie-deckd.exe` 托管，无需预装 Node.js，数据保存于 `~/.magpie-deck/`，首次启动自动无损迁移 `~/.magpie-agents` 设置）。

### 4. 源码构建与全量验证

前置依赖：**Rust (stable)**、**Node.js >= 22**、**Tauri 2 系统构建依赖**（Windows WebView2；Linux 需 `libwebkit2gtk-4.1-dev`）。

```powershell
npm --prefix apps/cockpit-ui ci && npm --prefix apps/cockpit-ui run build
cargo test --workspace
cargo build --release -p magpie-core --bin magpie-deckd
npx --prefix apps/cockpit-ui tauri build

# 门禁与 SDK / 穿戴单元测试
npm run check:honesty
npm run check:compliance
node --test packages/plugin-sdk/test/sdk.test.mjs
node --test apps/wear-vela/test/protocol.test.mjs
```

---

## 知识星球「枫琳agent社群」

欢迎加入 **「枫琳agent社群」**（星主：**夏韵鸿枫 / 鸿枫**，年费 **¥99/年**）：

- **专属技能包和配置模板**：提供同步更新的 Agent 指挥工作流模板、定制 `PetPack` 桌宠资产包与安全策略预设。
- **深度实战案例拆解**：从纯 Rust 微内核、Tailscale Pinned-TLS 组网、隐藏 Git Ref 快照到企微/QQ IM 审批闭环的完整工程复盘。
- **社区专家 1v1 答疑**：覆盖多 Agent 协同、桌面端 Tauri 2 打包签名及穿戴端适配难题的定向答疑。
- **新功能优先体验权**：第一时间获取新版本安装包、外部插件 SDK 案例与内测能力。

> 社群直达链接：[https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)（声明：知识星球为个人进阶技术学习社群，**不等同于企业或团队商业授权**。）

<p align="center">
  <img src="docs/assets/zsxq.jpg" width="220" alt="知识星球 枫琳agent社群" />
</p>

---

## 自愿赞赏与作者联系

如果 MapleOS 提升了你的多 Agent 协同效率，欢迎自愿赞赏支持开源持续迭代（完全自愿，不影响社区版非商用使用权利）：

| 微信公众号「鸿枫技术栈」 | 微信赞赏 | 支付宝赞赏 |
| :---: | :---: | :---: |
| <img src="docs/assets/wechat-public.jpg" width="200" alt="微信公众号 鸿枫技术栈" /> | <img src="docs/assets/wxPay.jpg" width="200" alt="微信赞赏" /> | <img src="docs/assets/zfb.jpg" width="200" alt="支付宝赞赏" /> |

- **作者**：**鸿枫 / hongmaple**（版权声明：`Copyright (c) 2026 鸿枫 (hongmaple)`）
- **作者官网**：[https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- **开源仓库**：[https://github.com/hongmaple0820/maple-os](https://github.com/hongmaple0820/maple-os)
- **商业授权邮箱**：`2496155694@qq.com`
- **作者微信号**：`mapleCx330` · **作者 QQ**：`2496155694`
- **技术交流 QQ 群**：`628043364`（**仅限技术交流**；商业授权请走邮箱、官网或联系作者微信/QQ）
- **X (Twitter)**：[https://x.com/hongmaple0820](https://x.com/hongmaple0820)
- **B 站（Bilibili）**：[https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)

---

## 开源许可与第三方致谢

自 `v3.0.0-rc.1` / `v3.0.0` 起，本主线采用 **MapleOS Community License v1.0**（Part I: PolyForm Noncommercial License 1.0.0 + Part II 附加条款），详见 [`LICENSE`](LICENSE) 与 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md)。`v2.2.0` 及以前旧版服务端架构保留于 `legacy/v2.2-server` 分支及原历史标签。严格遵循 AGPL-3.0 洁净室隔离规范。
