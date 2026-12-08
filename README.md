<h1 align="center">鹊枢（Magpie Deck）· <code>magpie-deck</code></h1>

<p align="center">面向多设备极客与 AI 原生开发者的跨端多 Agent 实时指挥甲板、灵动桌面 HUD、多桌宠协作舞台与零干涉微内核守护进程</p>

<p align="center">
  <strong>简体中文</strong> · <strong><a href=".github/README.md">English</a></strong> · <strong><a href="https://hongmaple0820.github.io/magpie-deck/">在线静态官网</a></strong> · <strong><a href="./CONTRIBUTING.zh-CN.md">参与贡献</a></strong>
</p>

> \[ **免费非商用** \] · \[ **允许二次开发** \] · \[ **强制署名与上游链接** \] · \[ **商业用途须联系作者付费授权 — [2496155694@qq.com](mailto:2496155694@qq.com)** \] · [查看完整许可协议](./LICENSE)

<p align="center">
  <a href="https://github.com/hongmaple0820/magpie-deck/actions/workflows/ci.yml"><img src="https://github.com/hongmaple0820/magpie-deck/actions/workflows/ci.yml/badge.svg" alt="CI"/></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-Community%20v1.0%20(Noncommercial)-10b981.svg" alt="License"/></a>
  <a href="https://nodejs.org/"><img src="https://img.shields.io/badge/Node.js-%3E%3D22-339933.svg" alt="Node.js"/></a>
  <a href="https://hongmaple0820.github.io/magpie-deck/"><img src="https://img.shields.io/badge/Website-GitHub%20Pages-6366f1.svg" alt="Docs Website"/></a>
  <a href="./CONTRIBUTING.zh-CN.md"><img src="https://img.shields.io/badge/PRs-welcome-f59e0b.svg" alt="PRs Welcome"/></a>
</p>

**鹊枢（Magpie Deck）** 把分散在多台 PC 与多款编码工具（Claude Code、Codex、DeepSeek Harness、Antigravity、OpenCode、Cursor、Magpie）中的 AI 会话统一收敛到一个低打扰、可证伪、高响应的指挥控制面中——在桌面上、在口袋里、在手腕上、在微信/QQ/B站里掌控全局脉搏，同时**严守「绝不触碰、修改或托管任何 Agent 的模型供应商、API Key、Prompt 模板或网关路由」底线**。

---

## 核心架构原则

1. **真值诚实性铁律（可证伪状态）**：
   - 每条会话必须明确声明 `source.kind`（`events` | `tap` | `registry` | `transcript` | `mtime` | `none`）。
   - 仅有文件写入时间 `mtime` 时**绝不猜测**为 `running` 或 `waiting`——强制降级为 `phase: "unknown"`。
   - 非 `mtime`/`none` 来源但处于 `unknown` 时，必须提供闭集机器原因码（`no-truth-source`、`no-evidence`、`unread`、`tap-mismatch`、`decode:<reason>`、`seq-gap:<detail>`），禁止散文。
   - 未定价模型用量严格保持 `costUsd: null` 与 `costQuality: "unknown"`（绝不伪造 `$0.00`）；缺失额度百分比保持 `"unknown"`（绝不落为 `0%`）。
2. **双零干涉铁律**：绝不读取、改写或接管任何 Agent 的模型供应商配置、API Key、Prompt 模板或路由网关。
3. **审批幂等锁与高危熔断**：
   - 每次审批请求分配全局/每环境严格单调递增的 `fenceToken`，重放、过期或冲突请求原子返回 HTTP `409 FENCE_CONFLICT`。
   - 手环（`vela` / `harmony` / `watchos` / `wear-notify`）与 IM（`wecom` / `wechat-kf` / `qq-official` / `qq-onebot` / `bilibili-dm` / `bilibili-danmaku`）渠道对 `high`/`critical` 风险指令**强制禁用一键放行**，返回 `403 HIGH_RISK_CIRCUIT_BREAKER`（仅允许 `deny`）。
4. **去中心化 P2P 网格与防降级安全**：Ed25519 持久设备身份（`environmentId`）、Tailscale/mDNS 发现、配对密钥仅写入 URL Fragment（`#pair=...`），强制 `https://` / `wss://` 远端连接并拒绝回环欺骗。
5. **AGPL-3.0 洁净室隔离**：严禁复制或衍生任何来自 `Coopanion`、`Cortico` 或 `wechat-download-api` 的代码、提示词或素材（详见 [THIRD-PARTY-NOTICES.md](./THIRD-PARTY-NOTICES.md)）。

---

## Monorepo 全景包拓扑（M0–M5 完整交付：19 个工作区包 + Rust 原生壳）

| 包目录 | 包名 | 职责 |
| --- | --- | --- |
| `packages/contracts` | `@magpie-deck/contracts` | 枚举常量、纯函数校验器（Session / Ask / Manifest / Lock / MeshPeer / `< 512B` WearableFrame / `PetPackV1` / Stage IPC）、10 个 MCP 工具契约与 SQLite DDL |
| `packages/i18n` | `@magpie-deck/i18n` | 原生内置 `en` / `zh` 双语词典、插值格式化、手环精简摘要与 IM 审批卡片模板 |
| `packages/plugin-sdk` | `@magpie-deck/plugin-sdk` | `definePlugin`、权限声明校验（`network:outbound` + `allowedHosts`）、受限能力代理、`createTestHostStub` |
| `packages/core` | `@magpie-deck/core` | `node:sqlite` WAL 五表存储、`RingBuffer`、`TruthEngine`、`ApprovalGate`、`UsageLedger`、`MeshNode`、`PluginHost` |
| `packages/client-runtime` | `@magpie-deck/client-runtime` | 跨端 P2P 多节点增量同步、`parsePairingUrl`、Ed25519 挑战认证与防降级路由 |
| `packages/pet-engine` | `@magpie-deck/pet-engine` | 多桌宠协同舞台、1D 防碰撞气泡求解、`PaperPlane` 传话轨迹与零 LLM `DialogueDirector`（60+ 剧本） |
| `apps/daemon` | `@magpie-deck/daemon` | `magpie-deckd` 守护进程、`daemon.lock`、IPC/Mesh 鉴权、HTTP+SSE、Workbench/Wearable/IM 与 10 MCP 端点 |
| `apps/desktop-rust` | `magpie-deck-stage` (Rust) | `tao`/`wry`/WebView2 每屏单透明舞台壳、Hitbox 穿透租约、`Alt+1..9` 无失焦快批与 OBS 隐身 |
| `apps/web-cockpit` | `@magpie-deck/web-cockpit` | HUD 4 形态（Bar/Notch/Orb/Dock）、多桌宠/OBS 剧场、3D 热敏交接小票 2.0、按需 T3 工作台与沙箱面板 |
| `apps/mobile` | `@magpie-deck/mobile` | React Native (New Arch + Nitro) 多节点移动端、高危生物识别确认、PTY 虚拟快捷栏、Android/iOS 手表桥接 |
| `apps/wear-vela` / `wear-harmony` / `wear-watchos` | `@magpie-deck/wear-*` | 小米 Vela `192×490` OLED、华为 Wear Engine（非华为自动降级 Tier 1）、Apple Watch 腕上扩展 |
| `plugins/builtin-hud-stage` | `@magpie-deck/plugin-hud-stage` | HUD 4 形态、多桌宠物理、`Focus Shield` 心流护盾与交接小票内置插件 |
| `plugins/builtin-t3-workbench` | `@magpie-deck/plugin-t3-workbench` | 按需懒加载 T3 工作台：目录树、分片 Diff、Git 隐藏 Ref 检查点、Worktree 与 2 MiB PTY |
| `plugins/builtin-wearable-bridge` | `@magpie-deck/plugin-wearable-bridge` | 四态腕上摩斯震动、`&lt; 512B` 帧编解码、`rk &gt;= 2` 熔断器与 Tier 1 富通知 / AVRCP 盲操 |
| `plugins/builtin-im-bus` | `@magpie-deck/plugin-im-bus` | 企微/微信客服 + 个人网关桥、QQ 官方/OneBot v11、B站私信与脱敏直播弹幕（SQLite 强绑定 + 群聊隔离） |
| `plugins/builtin-agent-scanners` | `@magpie-deck/plugin-agent-scanners` | 29 款编码 Agent 只读增量扫描器目录（零供应商配置读取、`mtime =&gt; unknown`） |
| `plugins/builtin-intel-radar` | `@magpie-deck/plugin-intel-radar` | 离线重置共识雷达、事件时刻不可变价格表、双语 AI 简报与免费额度情报 |
| `plugins/example-community-sandbox` | `@magpie-deck/plugin-example-sandbox` | 第三方 `community-sandbox` 子进程隔离示例（`<=64KB` UI 面板槽与崩溃零传染） |

---

## 安装与快速开始

> **环境要求**：Node.js `>= 22.0.0`（使用内置 `node:sqlite` 与纯 ESM，零第三方 npm 运行时依赖）；Rust 原生舞台壳可选需要 Rust/Cargo（已验证 `1.94.1`）。  
> **交付状态（M0–M5 全部就绪）**：19 个工作区包、Rust 原生舞台壳、`magpie-hud` 双栖薄桥接及全部门禁脚本均已落地通过；npm 正式包与离线 Release 压缩包将随首个打标版本同步发布。

### 1. `npx` 免安装直跑

```bash
# npm 正式发布后：
npx -y @magpie-deck/daemon

# M0 预览阶段直接从 GitHub 拉取运行：
npx -y github:hongmaple0820/magpie-deck
```

### 2. 全局 `npm install -g` 安装

```bash
# npm 正式发布后：
npm install -g @magpie-deck/daemon
magpie-deckd

# 或直接从 GitHub 全局安装：
npm install -g github:hongmaple0820/magpie-deck
```

### 3. GitHub Releases 离线 ZIP + 脚本离线安装

从 [GitHub Releases](https://github.com/hongmaple0820/magpie-deck/releases) 下载对应平台离线 ZIP 包与 `SHA256SUMS.txt` 后断网安装：

```powershell
# Windows (PowerShell)
.\install.ps1 -OfflineZip .\magpie-deck-win32-x64.zip
```

```bash
# macOS / Linux (Bash)
./install.sh --offline-zip ./magpie-deck-linux-x64.tar.gz
```

### 4. 源码构建与全链路门禁验证（M0 现已可用）

```bash
git clone https://github.com/hongmaple0820/magpie-deck.git
cd magpie-deck
npm install

# 运行全量工作区单元测试与集成测试
npm test

# 运行全链路门禁与发版/移动端本地试跑
npm run check:honesty
npm run check:compliance
npm run smoke:handshake
npm run soak:test
npm run dev:demo          # 启动本地演示控制面（Cockpit / Stage / OBS / QR / IM 绑定）
npm run release:test      # 校验双轨发版与 4 平台离线打包套件
npm run build:vela        # 打包 Xiaomi Vela .rpk（另支持 build:android / build:harmony）
```

> 双轨发版与离线部署细则见 [docs/RELEASE.md](./docs/RELEASE.md)，可直接运行 `.\release.ps1 -DryRun -AllowDirty` / `.\release.cmd` / `./release.sh`。

---

## 在线静态官网

- **GitHub Pages 官网**：[https://hongmaple0820.github.io/magpie-deck/](https://hongmaple0820.github.io/magpie-deck/)
- **源码位置**：[`docs/index.html`](./docs/index.html) / [`docs/site.css`](./docs/site.css) / [`docs/site.js`](./docs/site.js)（零构建，默认英文、支持 `中文 / EN` 与暗/亮色切换、交互式 4 方式安装命令生成器、`file://` 本地直开可用）
- **自动部署**：通过 [`.github/workflows/pages.yml`](./.github/workflows/pages.yml) 自动发布至 GitHub Pages

---

## 参与开源共建

欢迎提交 Bug 修复、契约改进、适配器与双语文档优化！请先阅读 [简体中文贡献指南](./CONTRIBUTING.zh-CN.md)（[English Contributing Guide](./CONTRIBUTING.md)），提交 PR 时请务必勾选 [PR 模板](./.github/PULL_REQUEST_TEMPLATE.md) 中的 **AGPL-3.0 洁净室核查项**。

---

## 许可证

> **免费非商用 · 允许二次开发 · 必须保留署名与上游 · 商用需联系作者付费授权**

版权所有 (c) 2026 鸿枫 (hongmaple)。本项目遵循 **[《Magpie Deck 社区许可协议 v1.0》](./LICENSE)**（Part I: PolyForm Noncommercial License 1.0.0 + Part II 附加条款）。

### 强制署名与上游声明

```text
本项目基于 Magpie Deck (鹊枢) 二次开发
原作者：鸿枫 / hongmaple
上游仓库：https://github.com/hongmaple0820/magpie-deck
本项目遵循《Magpie Deck 社区许可协议 v1.0》：见 LICENSE 文件
```

### 商业授权

**任何商业用途必须事先取得作者的书面授权并支付授权费用。**

- 邮箱：**[2496155694@qq.com](mailto:2496155694@qq.com)**（主题请注明「Magpie Deck 商业授权」）
- 微信：**`mapleCx330`**
- QQ：**`2496155694`**
- 作者官网：**[https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)**
- 项目官网：**[https://hongmaple0820.github.io/magpie-deck/](https://hongmaple0820.github.io/magpie-deck/)**

---

## 知识星球（枫琳agent社群）

加入 **枫琳agent社群**（星主：**夏韵鸿枫 / 鸿枫**，年费 **¥99/年**），与认真的 AI 编码开发者一起进阶：

- **专属技能包和配置模板**
- **深度实战案例拆解**
- **社区专家 1v1 答疑**
- **新功能优先体验权**

> 📌 知识星球直链：**[https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)**  
> **边界声明**：知识星球为个人/开发者进阶学习社群，**不等同于**商业授权；商业授权须通过邮箱或官网单独联系作者签约。

<p align="center">
  <img src="docs/assets/zsxq.jpg" alt="枫琳agent社群 · 知识星球" width="220" />
</p>

---

## 作者与自愿赞赏

如果 **鹊枢（Magpie Deck）** 为你的多设备 AI 编程工作流节省了时间，欢迎自愿赞赏支持持续迭代。

> **赞赏完全自愿，不影响你依据许可证享有的任何非商业使用权。**

<p align="center">
  <img src="docs/assets/wxPay.jpg" alt="微信赞赏" width="220" />
  &nbsp;&nbsp;&nbsp;&nbsp;
  <img src="docs/assets/zfb.jpg" alt="支付宝赞赏" width="220" />
</p>

**交流与联系方式：**

| 渠道 | 详情 |
| --- | --- |
| 作者 | **鸿枫 / hongmaple** |
| 作者官网 | [https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/) |
| 商业授权邮箱 | [2496155694@qq.com](mailto:2496155694@qq.com) |
| 作者微信 | `mapleCx330`（技术合作与商业授权联系） |
| 作者 QQ | `2496155694`（技术合作与商业授权联系） |
| QQ 群 | `628043364`（**仅限技术交流；商业授权请走邮箱、官网或联系作者微信/QQ**） |
| 知识星球 | [https://t.zsxq.com/6T5Eq](https://t.zsxq.com/6T5Eq)（`枫琳agent社群`，¥99/年） |
| GitHub 上游 | [https://github.com/hongmaple0820/magpie-deck](https://github.com/hongmaple0820/magpie-deck) |
