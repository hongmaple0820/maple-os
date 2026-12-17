<div align="center">

# MapleOS（`v3.0.0-rc.1`）

**纯 Rust 微内核 + Tauri 2 原生跨端 AI Agent 工作站、原生 MCP 网关、SCALE 工作流、多桌宠离线语音中心、IM 总线与 Android 伴侣**

[English README](README.md) · [插件与桌宠 SDK](../docs/PLUGIN-SDK.md) · [官方静态主页](https://hongmaple0820.github.io/maple-os/) · [GitHub Releases](https://github.com/hongmaple0820/maple-os/releases)

</div>

> **v3.0 主线与协议说明**：自 `v3.0.0-rc.1` / `v3.0.0` 起，`main` 承载 MapleOS 跨端工作站主线（沿用 **MapleOS Community License v1.0 / PolyForm Noncommercial 1.0.0**）；`v2.2.0` 及以前旧版服务端架构与原 MIT 文档保留于 `legacy/v2.2-server` 分支及历史标签 `v0.1.0`–`v2.2.0`。

---

## 核心定位与工程铁律（`v3.0.0-rc.1`）

**MapleOS（`v3.0.0-rc.1`）** 是一款本地优先、纯 Rust 驱动的独立桌面控制台与跨设备 AI Agent 工作站中枢：

- **双零干涉**：绝不读取、写入、修改或托管任何 Agent 的模型供应商、API Key 或 Prompt 模板；
- **7 态真值诚实性**：`27` 类扫描器 + `108+` Agent 发现；`mtime` 来源强制降级 `unknown`，缺省额度与未定价模型保持 `null`（`—`），绝不伪造 `$0.00` 或 `0%`；
- **审批栅栏与熔断**：`SQLite WAL` 单调 `fenceToken` 防并发误批；`rk >= 2` 高危指令在手环/企微/飞书/钉钉/QQ IM 端物理锁死“批准”按钮；群聊与 B 站直播弹幕物理切断控制面权限；
- **零割裂双栖**：微内核 `magpie-deckd`（HTTP `:3478` / 原生 `POST /mcp` / Pinned-TLS Mesh `:3479`）随 Tauri 2 原生安装包开箱即用，同时兼容 `magpie-hud` `:3477` 鉴权反向代理。

## 架构矩阵

- **15 个 Rust Crate（`crates/*`）**：`magpie-contracts` · `magpie-truth` · `magpie-scanners` · `magpie-delivery` · `magpie-usage` · `magpie-intel` · `magpie-pets`（`PetPack v1`）· `magpie-plugin-host`（`stdio-jsonrpc` + `connect-src 'none'` 沙箱 UI）· `magpie-mesh`（Ed25519 + 固定证书指纹 TLS `wss://`）· `magpie-wearable`（`<512B` 帧 + 4 种摩斯震动）· `magpie-workbench`（懒加载空闲 `0.0 MB`，`portable-pty`、Worktree 隔离与隐藏 Git Ref 快照）· `magpie-im`（企微/微信客服 AES-256-CBC、飞书 Event v2、钉钉 HMAC-SHA256、QQ OneBot v11/官方 WS、B 站弹幕舞台）· `magpie-orchestrator` · `magpie-core`（`magpie-deckd` 含原生 MCP 网关、6 份 Skills、SCALE 工作流与离线 Whisper/Piper 语音）。
- **多端应用**：`apps/desktop-tauri`、`apps/cockpit-ui`、`apps/mobile-flutter`（含 Android 悬浮桌宠与非 ADB 控机）、`apps/wear-vela`、`apps/wear-harmony`、`apps/wear-watchos` 与社区插件 SDK [`packages/plugin-sdk`](../packages/plugin-sdk/README.md)。

## 4 种安装与构建路径

1. **原生安装包（推荐，无需 Node.js）**：Windows `MapleOS_3.0.0-rc.1_x64-setup.exe` / `.msi`，macOS `.dmg`，Linux `.AppImage` / `.deb`，Android `MapleOS-3.0.0-rc.1-android-universal.apk`；
2. **包管理器**：`winget install hongmaple.MapleOS` / `brew install --cask hongmaple0820/tap/maple-os`；
3. **离线便携包**：`MapleOS-v3.0.0-rc.1-win-x64-portable.zip` 解压即用，首次运行无损迁移 `~/.magpie-agents`；
4. **源码构建与校验**：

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

## 知识星球「枫琳agent社群」

欢迎加入 **「枫琳agent社群」**（星主：**夏韵鸿枫 / 鸿枫**，年费 **¥99/年**）：

- 专属技能包和配置模板
- 深度实战案例拆解
- 社区专家 1v1 答疑
- 新功能优先体验权

直达链接：[https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)（声明：知识星球为个人学习交流社群，不等同于商业授权。）

<p align="center">
  <img src="../docs/assets/zsxq.jpg" width="220" alt="知识星球 枫琳agent社群" />
</p>

## 作者、自媒体、赞赏与开源协议

| 微信公众号「鸿枫技术栈」 | 微信赞赏 | 支付宝赞赏 |
| :---: | :---: | :---: |
| <img src="../docs/assets/wechat-public.jpg" width="200" alt="鸿枫技术栈" /> | <img src="../docs/assets/wxPay.jpg" width="200" alt="微信赞赏" /> | <img src="../docs/assets/zfb.jpg" width="200" alt="支付宝赞赏" /> |

- **作者**：**鸿枫 (hongmaple)**（版权声明：`Copyright (c) 2026 鸿枫 (hongmaple)`）
- **个人官网**：[https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- **开源仓库**：[https://github.com/hongmaple0820/maple-os](https://github.com/hongmaple0820/maple-os)
- **商业授权邮箱**：`2496155694@qq.com` · **微信**：`mapleCx330` · **QQ**：`2496155694`
- **技术交流 QQ 群**：`628043364`（仅限技术交流；商业授权请走邮箱、官网或联系作者微信/QQ）
- **X (Twitter)**：[https://x.com/hongmaple0820](https://x.com/hongmaple0820) · **B 站**：[https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)

详见根目录 [`../LICENSE`](../LICENSE) 与 [`../THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md)。
