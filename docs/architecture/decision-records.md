# MapleOS 关键架构决策记录（ADR）

> 记录从 `magpie-deck v2.0.0` 重构演进为 **MapleOS** 的全部重大技术与产品裁决：明确“保留什么、改造什么、抛弃什么”、取舍依据与未来演进路径。  
> **作者**：鸿枫 (hongmaple)

---

## ADR-001：保持 Rust Core + Tauri 2（弃用 Electron），移植 `magpie-hud` 5 层 Win32 无边框底座
- **状态**：已采纳
- **背景**：实机截图显示当前 Tauri `tao 0.38` 透明窗口在 Windows 11 产生实色标题栏遮挡；同时参考项目 `orca` 与 `Coopanion`/`dsh-pet` 基于 Electron，包体高达 200–400 MB 且多窗内存极高。
- **决策**：继续坚定使用 **Rust Cargo Workspace + Tauri 2 单体壳**，但不直接依赖 `tao` 易覆写样式的高级窗口 API；改为 1:1 移植已在 `magpie-hud` 实战验证的 **5 层 Win32 无边框透明方案**（`with_no_redirection_bitmap(true)` -> `win_chrome::apply` -> `DWMWA_COLOR_NONE` -> 同步 Win32 `ShowWindow(SW_SHOWNOACTIVATE)`/`SetWindowPos` -> `ensure()` bitmask 守护与双 `rAF` 现身）。
- **替代方案**：切换为 Electron（放弃，安装包膨胀 40 倍且违背轻量化桌面哨兵初衷）。
- **影响与演进**：需在 `apps/desktop-tauri` 增加 `--selftest-chrome` 自动化窗口回归检测；未来在 macOS/Linux 可平滑接入 `NSPanel` 与 Wayland `gtk-layer-shell`。

## ADR-002：废除单体 `server.rs` 与写空壳，建立 `Project / AgentDef / AgentInstance / Task` 核心工作站领域
- **状态**：已采纳
- **背景**：现行 `magpie-core/src/server.rs` 膨胀至 3,342 行，缺失 `Project` 实体，混淆目录扫描、进程启动与会话展示，导致无法支持多 Agent 真实协同。
- **决策**：将 `server.rs` 按领域拆分为独立模块（`projects`, `agents`, `sessions`, `orchestrator`, `bots`, `mesh`, `plugins`, `usage`）；把被动的“388 扫描列表”退回底层索引器，在前端和内核围绕 `Project -> AgentDef/Instance -> Session/Worktree` 建立一等公民操作体验。
- **影响**：Phase 1 需要做一轮 SQLite 表结构升级，老用户的 `~/.magpie-deck` 数据需提供平滑无损自动迁移与备份。

## ADR-003：多 Agent 编排采用「SQLite 状态机驱动的 `Run + Task DAG + Dispatch`」而非黑盒纯 LLM 对话 Swarm
- **状态**：已采纳
- **背景**：当前 `magpie-deck` 的多宠纸飞机仅有动画无协作实质；纯靠模型自由发消息的 Swarm 极易出现死循环、重复修改同一文件及 Token 失控。
- **决策**：借鉴 `orca` 已验证的编排内核，在新增 `crates/magpie-orchestrator` 中落地确定性事务状态机（`Run -> Task DAG(deps) -> Dispatch -> Mailbox -> DecisionGate`），强制每个并发 Worker 隔离在独立 Git Worktree 中，默认采用角色明确的 **Agent Team** 模式，Worker 默认禁止自批工具权限。
- **演进路径**：Phase 2 先打通本机及已配对 `Execution Host` 调度；Phase 5 可在严格限额门控下开放 Swarm 批量盲测模式。

## ADR-004：坚持「双零干涉」与「真值诚实门禁」，拒绝像 `agent-hud-open`/`Coopanion` 那样接管 API Key
- **状态**：已采纳
- **背景**：`agent-hud-open` 会读取浏览器/钥匙串 Cookie 并保存 API Key；`Coopanion` 内置 14 家供应商路由与密钥管理。这极易触犯开发者的凭证安全底线并让 MapleOS 沦为又一个 API 套壳客户端。
- **决策**：**绝对不读取、存储或代理任何 Agent 的大模型供应商密钥**；所有 LLM 能力均通过外部受监管 CLI（`claude`/`codex`/`dsh`/`opencode` 等）或用户自带本地配置运行；HTTP MCP 则通过 `Zero-Secret Bridge` 仅保管 MCP 外联认证而不向 Agent 泄露明文环境变量；所有指标强制执行 `source.kind` 与不可变时间快照计价规则。
- **影响**：面对部分黑盒闭源客户端（如 Cursor/Cline）只能如实标为 `unknown (no-truth-source)`，以可信度换取长期口碑。

## ADR-005：本地事件与状态存储采用「SQLite WAL + FTS5 + 持久 EventLog + `tokio::broadcast`」，不引入 Redis / Postgres
- **状态**：已采纳
- **背景**：单机与小型个人多端协同若硬引入 Redis Streams、PostgreSQL 或独立向量库，会导致 Windows 安装包臃肿、后台常驻进程过多且故障面成倍放大。
- **决策**：全部本地领域状态、DAG 事务、`usage_ledger`、`EventLog` 增量流与全文检索统一收敛进单文件内嵌 SQLite WAL（`rusqlite`）；仅高吞吐终端字节流旁路走内存 `RingBuffer`。云端 Postgres 仅作 Phase 5 可选团队自部署组件。

## ADR-006：桌面 HUD 融合方案：4 形态自适应 + `DockEnds` 收容 + 渐进式边缘流光
- **状态**：已采纳
- **背景**：`magpie-hud` 的 4 形态（`bar`/`notch`/`dock`/`orb`）及 4 边磁吸变形实用性极强；`agent-hud-open` 的 `DockEnds(head/tail)` 与 `FadeRing` 完美解决了长任务多提醒时的屏幕噪音问题。
- **决策**：保留 `magpie-hud` 的 4 形态与 `resolveHudEngines` 仅看活跃节点过滤规则（默认隐藏 0 活跃历史总量），加入 `DockEnds` 胶囊与可降级 CSS/WebGPU 边缘流光，并让纸飞机真正订阅 `agent.communication` 真实事件。

## ADR-007：桌面宠物重塑方案：单带/紧凑向量多宠 + 1:1 Agent 角色绑定 + `PetPack v1` 按需接入
- **状态**：已采纳
- **背景**：`dsh-pet` 每只宠起一个 Electron 窗体在多宠场景下会吃光内存（400–700 MB），而当前 `magpie-deck` 6 只相同暗色 SVG 与重复「羽伴」严重影响美感。
- **决策**：统一保持紧凑透明舞台承载，优先提供高区分度的多角色矢量皮肤（按绑定 Agent 类型与职责显示专属徽章/配饰，废除「羽伴」重名），服务端打通 `tick_physics` + 1D 排斥 + `dsh-pet` 式确定性口语转译，引入 OS 全屏/闲置 `0 fps` 自动停帧；对 `PetPack v1`（VP9-Alpha `.webm`/`.mov`）采用 LRU 缓存按需启用。

## ADR-008：Bot 升级定位：从「IM 审批转发器」进化为「有灵魂、有记忆、可委派任务的智能实体」
- **状态**：已采纳
- **背景**：当前 `magpie-im` 仅支持 4 个简单文本指令且部分外推通道处于未接线状态。
- **决策**：借鉴 `orca` `SOUL.md`/`MEMORY.md` 理念（洁净室原生实现），在 `Bot Center` 让每个 Bot 拥有独立项目绑定、可审计 Git 记忆与 Cron/Webhook 自动化调度器，同时继续保留 MapleOS 独有的 **IM 群聊/弹幕物理隔离 + `rk >= 2` 审批熔断闸** 与国内企微/QQ/B 站原生生态优势。

## ADR-009：跨设备坚持「Execution Host 单一权威主副本 + Outbox 队列」模型，继续沿用 Flutter
- **状态**：已采纳
- **背景**：`apps/mobile-flutter` 已具备完整四 Tab UI、Biometric、`xterm` 及可编出的 `70.1 MB` Android Release APK；当前真问题是移动端未持久化凭证、Mesh 假 mDNS、无离线重同步机制。
- **决策**：保留 Flutter 技术栈，补齐安全存储与本地队列，不重做 RN；同步语义明确采用 **Execution Host 权威定序（`epoch + seq` + 单调 `fenceToken`）** + 客户端离线 `Outbox`，严禁在早期引入复杂多主 CRDT。

## ADR-010：外部插件升级为「4 级权限与零网沙箱机制」，清理 5 个内置假开关
- **状态**：已采纳
- **背景**：审计发现 `magpie-plugin-host` 启动外部 RPC 插件时继承了宿主的 `HOME`/`USERPROFILE`（暴露 `daemon.token`），且 5 个内置插件开关实际空转。
- **决策**：剥离所有子进程宿主敏感环境变量并绑定 OS Job Object，强制执行 `Manifest` 声明的权限与网络白名单；UI 槽强制不透明源 `sandbox="allow-scripts"` + `connect-src 'none'`；删除伪装插件闭包的无用开关，只留真实可控生命周期。

## ADR-011：严守开源合规与 `AGPL-3.0` / `CC BY-NC-SA` 洁净室红线
- **状态**：已采纳
- **背景**：`Coopanion` 为 `AGPL-3.0-or-later`，`dsh-pet`「大肥鱼」美术为 `CC BY-NC-SA 4.0`，而 MapleOS 使用 `PolyForm Noncommercial 1.0.0` + 商业授权模式。
- **决策**：严格禁止复制上述任何受限仓库源码、提示词或美术文件；所有参考能力（鼠标穿透租约、口语工具模板、透明记忆、工作台协同）100% 在隔离环境下由 Rust/TS 原生重写并持续受 `scripts/check-compliance.mjs` 扫描守卫。

---

## 现有 `magpie-deck` 资产精确处置清单

| 现有模块 / Crate | 处置决定 | 工程执行要点 |
| :--- | :---: | :--- |
| `crates/magpie-contracts` | **保留并扩展** | 保留全部诚实性与审批熔断契约；扩充 `Project`、`AgentDef/Instance`、`Workflow/Task`、`Bot` 结构 |
| `crates/magpie-truth` | **保留（小修）** | 保留 Zstd/Event/Tap 高精度折叠核心；解除 `truth_corpus_parity.rs:92` 本机硬编码路径 |
| `crates/magpie-delivery` | **保留并接入 Adapter** | 作为底层无侵入投递适配器并入 `AgentRuntimeAdapter`；补齐 Claude 同步权限 Hook |
| `crates/magpie-usage` | **升级重构** | 保留不可变时间快照计价；停用每次轮询全读 JSONL，接入 SQLite `usage_ledger` 增量写入 |
| `crates/magpie-scanners` | **升级重构** | 保留 108 目录与 27 类扫描；移出同步 Axum 路径放入后台增量索引队列，归档沉睡会话 |
| `crates/magpie-workbench` | **拆解留精去粗** | **保留** `pty.rs` (2 MiB RingBuffer) 与 `git_ops.rs` (Worktree/隐藏 Ref)；**废弃重写** `launcher.rs` 为受监管 `AgentSupervisor` |
| `crates/magpie-mesh` | **升级重构** | 保留 Ed25519+pinned-TLS WSS；替换假 mDNS、注入真额度、加 `Outbox` 与 `epoch+seq` 重放 |
| `crates/magpie-wearable` & `apps/wear-*` | **重构与诚实分层** | 保留 `<512B` 帧与 Tier-1 `RemoteInput`；清理 Android Tier-2 反射空桩并显式标注真机/SDK 状态 |
| `crates/magpie-core` | **重度重构** | 保留原子 `fenceToken`；拆分 3,342 行 `server.rs`；清理死表与未读开关；加密 IM Secret；持久化 `EventBus v2` |
| `crates/magpie-im` | **升级重构** | 保留安全门禁与协议解析；接入已实现但未挂载的外推路由；升级对接 `Bot Center` 记忆与自动化 |
| `crates/magpie-pets` & `PetSvg.tsx` | **重构（局部推倒）** | **保留** `PetPack v1` 加载与安全边界；**废弃重做**重名「羽伴」兜底、克隆暗色鸟贴图及未连线的物理循环 |
| `crates/magpie-plugin-host` & `plugin-sdk` | **安全加固** | 修复 `HOME` 变量泄漏、加 Job Object 与权限校验、提供双向 Host API、删除 5 个空闭包内置开关 |
| `crates/magpie-intel` | **保留（解耦插件化）** | 作为可选内置雷达保留（配 SQLite TTL 缓存），不耦合主工作台关键路径 |
| `apps/desktop-tauri` (`win32_chrome`, `lib.rs`) | **推倒重写** | 按 `magpie-hud` 5 层 Win32 方案彻底重构透明浮窗管理、修复 `try_attach`、恢复应用内更新、去除 `csp: null` |
| `apps/cockpit-ui` (`CockpitApp`, `HudView`) | **推倒重写 IA** | 告别 8-Tab 后台与 `0/388` HUD；按 `ui-ux-specification.md` 重构 7 入口工作站与 `active-only` HUD |
| `apps/mobile-flutter` | **加固升级** | 保留现有 4 Tab/xterm/指纹架构；补齐钥匙串与 SQLite 持久化、修复 iOS NSE 拉取与死开关 |
| `magpie-hud` 兼容桥 | **永久保留** | 保持 `deck-bridge` 对接，确保既有用 `magpie-hud` 插件用户无缝享受到独立真核而不降级 |
