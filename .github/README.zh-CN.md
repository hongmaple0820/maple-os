<div align="center">

# 鹊枢 Magpie Deck（`v2.0.0-rc.0`）

**纯 Rust + Tauri 2 独立 AI Agent 控制台、多桌宠协作舞台、IM 机器人总线与手机/穿戴闭环伴侣**

[English README](README.md) · [插件与桌宠 SDK](../docs/PLUGIN-SDK.md) · [在线官网](https://hongmaple0820.github.io/magpie-deck/)

</div>

---

## 核心定位

**鹊枢（Magpie Deck v2.0）** 是一款本地优先的独立桌面控制台与跨设备监控中枢：**绝不修改底层 Agent 的模型供应商、Prompt 或 API Key**，专注于会话实时感知（7 态 `TruthState`）、RiskGuard 高危审批与回复、工作台终端/Diff、多桌宠互动、IM 渠道接管以及手机/穿戴闭环联动。

## v2.0.0-rc.0 架构亮点

- **13 个 Rust 核心工作区 Crate（`crates/*`）**：
  - `magpie-contracts` · `magpie-truth` · `magpie-scanners` · `magpie-usage` · `magpie-intel` · `magpie-workbench`
  - `magpie-pets`：支持最多 6 只同台桌宠、1D 碰撞防重叠斥力场、纸飞机跨宠协同与 `PetPack v1`（VP9/HEVC 透明视频皮肤包）
  - `magpie-plugin-host`：支持 `builtin-crate` / `external-rpc`（`stdio-jsonrpc` 子进程隔离，自动剥离 `MAGPIE_DAEMON_TOKEN` 等敏感凭证，3 秒 RPC 超时与 64 KiB JSONL 上限）
  - `magpie-im`：内置企业微信/微信客服回调（`/webhook/wecom` + AES-256-CBC 加解密）、QQ OneBot v11 WebSocket Worker、B 站直播弹幕仅驱动桌宠表演（与控制面严格隔离）、DM `/bind` 配对白名单及 15 分钟高危确认熔断
  - `magpie-mesh` · `magpie-wearable` · `magpie-delivery` · `magpie-core`（端口 `3477` HTTP/SSE 守护进程 `magpie-deckd`）
- **Tauri 2 桌面端与 React 驾驶舱（`apps/desktop-tauri`, `apps/cockpit-ui`）**：
  - 支持 Windows / macOS / Linux 原生安装包构建（`.github/workflows/release-desktop.yml`）
  - 插件面板在严格沙箱 `<iframe sandbox="allow-scripts">` 与 `connect-src 'none'` CSP 下运行
  - 与 `magpie-plugin-pack`（`magpie-hud`）保持 `3477` 端口鉴权反向代理零降级兼容
- **移动端与穿戴端（`apps/mobile-flutter`, `apps/wear-vela`, `apps/wear-harmony`, `apps/wear-watchos`）**：
  - Flutter 手机端 + 小米 Vela / HarmonyOS / watchOS 穿戴端快捷审批与状态同步

## 从源码构建与验收

环境要求：**Rust (stable)**、**Node.js >= 22**、**Tauri 2 系统构建依赖**（Windows 需 WebView2）。

```powershell
# 1. 构建前端资源（供 Tauri 打包内嵌）
cd apps/cockpit-ui
npm install
npm run build

# 2. 回到根目录执行全量 Rust 测试与 Release 构建
cd ../..
cargo test --workspace
cargo build --release -p magpie-core --bin magpie-deckd
cargo build --release -p magpie-deck

# 3. 执行 Wear Vela 测试及诚实性/合规门禁
cd apps/wear-vela
node --test test/*.test.mjs
cd ../..
npm run check:honesty
npm run check:compliance
```

## 扩展与文档

- [插件与桌宠资产包 SDK（v2.0）](../docs/PLUGIN-SDK.md)
- [v2.0 架构总纲](../docs/magpie-deck-v2-master-plan.md)
- [贡献指南](../CONTRIBUTING.zh-CN.md)

## 作者、社群、自媒体与商业授权

- **作者**：**鸿枫 (hongmaple)**
- **个人官网**：[https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- **开源仓库**：[https://github.com/hongmaple0820/magpie-deck](https://github.com/hongmaple0820/magpie-deck)
- **商业授权邮箱**：`2496155694@qq.com`
- **微信号**：`mapleCx330` · **QQ**：`2496155694`
- **技术交流 QQ 群**：`628043364`（仅限技术交流；商业授权请走邮箱、官网或联系作者微信/QQ）
- **X (Twitter)**：[https://x.com/hongmaple0820](https://x.com/hongmaple0820)
- **B 站（Bilibili）**：[https://space.bilibili.com/435181713](https://space.bilibili.com/435181713)
- **微信公众号**：**鸿枫技术栈** · **知识星球**：**枫琳agent社群**（[https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)）

| 知识星球「枫琳agent社群」 | 微信公众号「鸿枫技术栈」 | 微信赞赏 | 支付宝赞赏 |
| :---: | :---: | :---: | :---: |
| <img src="../docs/assets/zsxq.jpg" width="160" alt="枫琳agent社群" /> | <img src="../docs/assets/wechat-public.jpg" width="160" alt="鸿枫技术栈" /> | <img src="../docs/assets/wxPay.jpg" width="160" alt="微信赞赏" /> | <img src="../docs/assets/zfb.jpg" width="160" alt="支付宝赞赏" /> |

## 开源协议

详见根目录 [`../LICENSE`](../LICENSE) 与 [`../THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md)。版权所有 © 鸿枫 (hongmaple)。
