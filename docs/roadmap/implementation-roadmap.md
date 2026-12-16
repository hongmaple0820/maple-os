# MapleOS 详细实施路线图（Phase 0 – Phase 5）

> **核心原则**：严守垂直闭环、每阶段可单独发版验证，**绝不把所有高级能力一次性硬塞进 MVP**；优先修复已实锤的 Win32 白条/闪退体验债与核心模型缺位，再依次点亮多 Agent DAG 编排、具身交互、多设备持久化同步及生态能力。  
> **作者**：鸿枫 (hongmaple)

---

## 阶段总览与里程碑依赖

```mermaid
flowchart LR
    P0["Phase 0: 审计定案与技术止血"] --> P1["Phase 1 (MVP v2.1): 核心工作站 + 真无边框HUD"]
    P1 --> P2["Phase 2 (v2.2): 多 Agent 真实 DAG 协作与控制室"]
    P2 --> P3["Phase 3 (v2.3): 新一代桌宠编队 + 智能 Bot 中心"]
    P1 --> P4["Phase 4 (v2.4): 多设备离线协同 + 穿戴硬件深化"]
    P2 --> P4
    P3 --> P5["Phase 5 (v3.0): Skills/MCP 统一网关 + 插件沙箱与团队协作"]
    P4 --> P5
```

---

## Phase 0：现状审计与架构决策（已完成本轮研究规划）

- **目标**：彻底盘点 `magpie-deck` 与 5 个参考仓库的真源码能力、对齐目标定位与数据/安全边界，锁定待保留/重构/废弃清单。
- **用户价值**：避免再做“看起来很全但实机标题栏白条、388 列表卡死、无真多 Agent 协作”的返工设计。
- **功能范围**：不改动业务代码；输出 6 份工程级规划与架构文档并通过合规门禁。
- **技术任务**：完成 5 大竞品 + 目标产品源码/实机取证；清理历史遗留 `.gradle`/临时脏文件清单（进入代码阶段首动作）。
- **前置条件**：用户确认本规划方案，授权进入代码阶段。
- **风险**：若直接跳过 Phase 0 规划即改代码，极易出现 `server.rs` 继续膨胀与 `tao` 样式冲突复发。
- **验收标准**：6 份文档全部落盘于 `docs/`，通过 `node scripts/check-compliance.mjs`；所有结论具备 `file:line` 或实测证据。
- **可交付成果**：`docs/{research,product,architecture,design,roadmap}/*.md`。

---

## Phase 1（MVP · v2.1）：核心工作站底座与 Win11 无边框彻底修复

> **MVP 使命**：打磨出“开箱即可当主力桌面多 Agent 指挥台”的稳定版本——零白条遮挡、零卡顿、能管项目、能管会话与实例、能真计费入库。

- **目标**：建立 `Project / AgentDefinition / AgentInstance / Session` 核心数据模型与受监管启动器；拆分 `magpie-core`；移植 `magpie-hud` 5 层 Win32 无边框架构；落地全新 7 入口 Cockpit IA 与 `active-only` HUD。
- **用户价值**：Windows 11 安装即用，HUD 与桌宠再无白/蓝标题栏遮挡；从 388 条杂乱列表解放出来，以「项目」为核心组织 AI 工作，所有终端启动都有日志与退出监管。
- **功能范围**：
  1. 桌面壳 5 层 Win32 透明防护 + `--selftest-chrome` + 修复 `try_attach_existing_daemon()` + 恢复真应用内更新 (`tauri-plugin-updater` 签名密钥或安全下载安装器)；
  2. 新 SQLite Schema（`projects`, `agent_definitions`, `agent_instances`, `sessions`, `messages`, `events`, 启用 `usage_ledger` + `FTS5` 检索）；
  3. 拆解 `crates/magpie-core/src/server.rs`（按领域拆路由 module）与异步后台增量索引器；
  4. 替换 `launcher.rs`（`Stdio::null()`）为 `AgentSupervisor` + 统一 `AgentRuntimeAdapter`（先落地 DSH / Codex / Claude / OpenCode 4 个核心 Runtime + 其余 20+ 只读兼容）；
  5. 升级 `CockpitApp.tsx` 为 `AppRail`（7 入口优先点亮 Control Room / Projects / Sessions / Agents / Settings）+ 隐藏 Git Ref & Worktree 集成进 Project Workspace；
  6. 升级 `HudView.tsx` 严格遵守 `hudShowOnlyActive`、`opacity`、4 态紧凑显示与真实跳转，解决侧栏主机名溢出问题，并保证 `magpie-hud` 桥接零退化。
- **核心技术任务**：
  - [P0] 在 `apps/desktop-tauri/src/` 移植 `magpie-hud/desktop-rust/src/platform.rs` 的 `win_chrome::apply/ensure` + `ShowWindow(SW_SHOWNOACTIVATE)` + `.with_no_redirection_bitmap(true)` + `--selftest-chrome`，删掉 `tauri.conf.json` 的 `"csp": null`；
  - [P0] 重构 `crates/magpie-core/src/{storage,server,event_bus}.rs`：新增 `projects`/`agent_definitions`/`agent_instances`/`events` 表，后台增量扫描不再阻塞 HTTP，接入 `usage_ledger` 批量增量写库；
  - [P0] 重写 `crates/magpie-workbench/src/launcher.rs` -> `supervisor.rs`（保留 PTY/stdout/stderr/exit_code 监听与孤儿回收）；
  - [P1] 修复 `crates/magpie-plugin-host/src/external_rpc.rs:255` 移除 `HOME`/`USERPROFILE` 泄漏并删掉 5 个无效果的空闭包内置插件；
  - [P1] 在 `apps/cockpit-ui/src/` 按功能模块拆解 1,379 行 `CockpitApp.tsx`，落地 Project Workspace + Session Split View + `HudView` `hudShowOnlyActive` 过滤；
  - [P1] 修复 `crates/magpie-truth/tests/truth_corpus_parity.rs:92` 硬编码绝对路径，改用仓库相对测试夹具。
- **依赖关系**：依赖 Phase 0 架构定稿。
- **风险与缓解**：
  - *风险*：数据库迁移可能影响老用户 `~/.magpie-deck` 数据；*缓解*：使用可回退的版本化迁移脚本 + 自动备份旧 `.sqlite` 文件；
  - *风险*：Tauri `2.x` 与原生 Win32 样式抢占；*缓解*：在 CI 与本机运行 `--selftest-chrome` 自动化校验 `WS_CAPTION == 0 && win_rect == client_rect`。
- **验收标准**：
  1. 双击 `.msi`/`.exe` 安装后在 Win11 桌面实测 **0 标题栏白条、0 侧栏文字重叠、HUD 在 0 任务时不显示 `0/388`**；
  2. 在 `Projects` 下可建项目、起受监管 Claude/Codex 会话、实时看 PTY 输出、做隐藏 Git Ref 快照回滚；
  3. 列表与 `/api/hud-snapshot` P95 响应 `< 20ms`，`usage_ledger` 查询有真实增量行，外部插件子进程无法读取 `daemon.token`；
  4. `cargo test --workspace` + 前端 Playwright/组件测试 + `magpie-hud` `263` 测试全绿。
- **可交付成果**：`MagpieOS v2.1.0` Windows 安装包 + 拆分重构后的 Rust Core + 新版 `cockpit-ui`。

---

## Phase 2（v2.2）：多 Agent 真实 DAG 协作与控制室

- **目标**：建设真正结构化的多 Agent 编排调度引擎（`Workflow / Run + Task DAG + Dispatch + Mailbox + DecisionGate`）与可视化的 Multi-Agent Control Room。
- **用户价值**：让用户真正下达一个跨模块工程目标后，由总控 Agent 自动拆分依赖任务、分派不同 Agent 在独立 Git Worktree 并发实现、遇到关键决策弹出审批门控、完工后汇总验收。
- **功能范围**：
  1. `crates/magpie-orchestrator`（新增独立 Crate）：`Workflow`/`Task`/`TaskDependency`/`AgentAssignment`/`AgentCommunication` 持久表与 DAG 拓扑环检测/收敛评估；
  2. `Dispatch` 执行循环与协调者唤醒机制（含超时控制、最多 3 层嵌套限制、Worker 报错按 `--retry-of` 换绑重试）；
  3. 协调者信箱 (`@all`, `@idle`, `@<role>`) 及 `DecisionGate` 跨端阻塞审批（保持“Worker 默认不可自批工具权限”的安全基线）；
  4. Control Room UI：交互式 Task DAG 状态图 + 实时 Mailbox 对话与 Artifact 交付汇总卡 + 6 种协作模式模板（Manager/Worker、Planner/Executor 等）；
  5. 真实驱动 HUD `FlightLayer` 纸飞机飞行与受阻坠落动效。
- **依赖关系**：强依赖 Phase 1 的 `AgentDefinition/Instance`、`EventBus v2` 与 Worktree 管理器。
- **风险与缓解**：*风险*：Swarm/并发失控造成大量无效消耗；*缓解*：默认采用固定编制 `Agent Team` 模式，强制每 Workflow 最大并发锁与 Token 预算上限熔断。
- **验收标准**：通过端到端编排测试——1 个 Planner 拆解 3 个带前后依赖的 Task，2 个并发 Worktree Worker 真实改码交付并通过人类 1 次 `DecisionGate` 审批后收敛收口。
- **可交付成果**：`magpie-orchestrator` Crate + Control Room UI + `v2.2.0` 安装包。

---

## Phase 3（v2.3）：新一代桌宠编队与智能 Bot 中心

- **目标**：让桌宠摆脱“克隆静物贴图”，成为 1:1 映射真实编排的伴随交互层；把 `magpie-im` 升级为具备灵魂、记忆、定时自动化与安全围栏的 Bot Center。
- **用户价值**：电脑边上的每只小宠对应明确 Agent（如“架构鹊/编码鹊/审计鹊”），开口即播报真实工具流（零大模型费）、会接住协作纸飞机、会在你回座时递交 3D 交接小票；同时企微/QQ/Slack/GitHub 里的 Bot 能主动巡检、带记忆汇报并在高危时拒绝越权执行。
- **功能范围**：
  1. **桌宠重塑**：升级 `PetSvg`（或 Lottie/Rive 轻矢量皮肤）区分至少 6 位主打 Agent 外观/配饰；取消「羽伴」兜底重名；接入 `PetDirector::tick_physics` + 1D 防遮挡排斥 + 确定性工具转译器 (`tool_detail` 脱敏版) + `1.5s` 完工沉降 + OS 全屏/闲置 `0 fps` 暂停；
  2. **3D 热敏交接小票 2.0**：支持锁屏/下班阶段总结（多任务修改数 + 真实费用）；
  3. **Bot Center**：落地 `Bot`（独立目录 `SOUL.md` + `MEMORY.md` + Git 提交版记忆）、`BotChannel`（按 OS 钥匙串/DPAPI 密文存密钥，**接线完 `push_wecom_message`、模板卡片、QQ 官方 WS 与 B 站私信**）；
  4. **Automations 引擎**：60s 调度循环 + Cron/RRULE + `--precheck` Shell 预检 + 夜间记忆整理与工作日只读巡检，保留群聊与弹幕 100% 物理审批锁定。
- **依赖关系**：依赖 Phase 1（EventBus v2 + 安全存储）与 Phase 2（Task 派发接口）。
- **风险与缓解**：*风险*：透明视频桌宠吃 CPU；*缓解*：默认超轻矢量 + LRU 缓冲控制，仅 `PetPack v1` 按需解码视频，且全屏/锁屏立刻暂停渲染与轮询。
- **验收标准**：实机多宠编队互撞排斥、气泡不重叠、全屏游戏自动零帧隐退；企微/OneBot 真机完成“外推高危拦截 `403` + 绑定创建项目任务”闭环；B 站直播弹幕仅触发宠互动且 0 越权路径。
- **可交付成果**：`Bot Center` 页面 + 升级版 `Pet Stage` + 全通 `magpie-im`。

---

## Phase 4（v2.4）：多设备离线协同、移动端持久化与穿戴深化

- **目标**：把 `magpie-mesh` 从“在线临时转发”升级为具备本地持久化、断线重同步、冲突仲裁与清晰远端执行权的真跨端网络，同时打通真机穿戴。
- **用户价值**：手机重启不再丢失已配对电脑；家里的电脑离线期间手机草稿排队不丢；出差在路上用手机在家里台式机启动 Worktree 编排跑测；手环抬腕完成安全低危审批。
- **功能范围**：
  1. **Mesh 协议升级 (`magpie-mesh`)**：接入真实 `mdns-sd` 局域网发现（替换假 mDNS）；修复 `quotas: {}` 同步真值；新增 `epoch + seq` 状态增量包、Artifact 分块传输与 `Device` 撤销同步队列；
  2. **Execution Host vs Display Client 权威路由**：支持桌面主控 PC 代理手机访问其他已配对 SSH/Tailscale 节点；
  3. **Flutter 移动端加固 (`apps/mobile-flutter`)**：用 `flutter_secure_storage` + 本地 SQLite 持久化 Ed25519 密钥、配对节点列表、离线 Outbox 动作队列；修复 iOS `NotificationService.swift` 鉴权拉取真审批摘要与策略开关；
  4. **穿戴真实集成**：保留并打磨 Tier-1 全厂商 `RemoteInput` + 4 波形摩斯震动；在获取签名证书/官方 SDK AAR 的真机环境完成至少 1–2 款 Tier-2（小米 Vela / WatchOS / HarmonyOS）联调，未接入前 UI 显式提示连接状态而非静态假成功。
- **依赖关系**：依赖 Phase 1–3 核心实体与事件序号体系。
- **风险与缓解**：*风险*：多端同时改同一个任务状态；*缓解*：Execution Host 单一权威主副本 + `fenceToken` 冲突 `409` 拦截。
- **验收标准**：双 PC（Tailscale）+ Android 实机 APK 完成断网草稿排队 -> 重连 `epoch+seq` 自动补发 -> 跨端批准单调消卡（`<300ms`）；手机冷重启后所有配对主机与历史草稿 100% 保留。
- **可交付成果**：`v2.4.0` 桌面端 + Android Release APK + 跨设备同步协议。

---

## Phase 5（v3.0）：生态扩展、MCP/Skills 统一网关与团队协作

- **目标**：建成面向社区与小团队的可扩展 AI 工作站生态（Skills/MCP 统一管家、4 级权限隔离外部插件、知识检索增强与团队共享基础）。
- **用户价值**：一键给本机 10+ 种 CLI 工具同步同一套 Skills 与“不暴露密钥的 HTTP MCP 代理”；安全安装社区 UI/工具扩展而不担心盗取本地 Token；为团队共享 Bot 与项目看板提供可选中继部署。
- **功能范围**：
  1. **Zero-Secret HTTP MCP 代理 + 11 家 CLI 配置统一读写**；
  2. **Discovery-Stub Skills 分发引擎**（`.agents/skills` + 各 CLI 目录原子同步）；
  3. **Plugin Host v2**：4 级权限模型 (`data` / `declarative` / `sandboxed-ui` 无网 `<webview>` / Job-Object `external-rpc`) + 双向 Host API + 审计日志界面；
  4. **可选增强**：SQLite FTS5 + 局部向量索引（按需启用）；自托管轻中继部署模板（Cloudflare Worker + Optional Postgres Team Index）。
- **验收标准**：外部恶意构造的插件无法访问外网、无法读取宿主环境变量与 `daemon.token`，所有敏感操作弹窗需人类 `SecuritySurface` 明确授权并写入 `AuditLog`。

---

## 模块开发优先级与下一阶段立即启动清单

### 优先级总表（P0–P3）
| 优先级 | 模块 | 归属阶段 | 核心动因 |
| :---: | :--- | :---: | :--- |
| **P0** | Win32 5 层无边框窗口修复 + `hudShowOnlyActive` + `try_attach` 修复 | Phase 1 | 解决实机截图中最致命的视觉遮挡与启动隐患 |
| **P0** | 核心数据模型 (`Project` / `AgentDef` / `AgentInstance` / `Session` / `EventBus v2`) + `AgentSupervisor` | Phase 1 | 摆脱“388 扫描后台”和无人监管 CLI 启动，确立工作站骨架 |
| **P0** | Cockpit 新工作站 IA（Control Room / Project / Split Session）与 `usage_ledger` 启用 | Phase 1 | 确立核心用户日活主力工作流 |
| **P1** | 多 Agent `Run + Task DAG + Dispatch + Mailbox + DecisionGate` 编排与 Control Room UI | Phase 2 | 兑现 MapleOS 最核心的并发生产力差异化 |
| **P1** | 新版桌宠（差异化外形/1D 排斥/确定性转译/闲置 0fps）与 `FlightLayer` 真纸飞机 | Phase 3 | 将视觉爆点转化为低开销有温度的真实辅助 |
| **P1** | Bot Center（`SOUL.md`/`MEMORY.md` + 已写未接线 IM 渠道闭合 + Automations） | Phase 3 | 把 Bot 从命令中继变成数字队友 |
| **P2** | `magpie-mesh` 真实 mDNS + `epoch+seq` 重同步 + Mobile 密钥/Outbox 持久化 | Phase 4 | 兑现多机多端离线不丢状态与远控闭环 |
| **P2** | 外部插件沙箱隔离 + Zero-Secret MCP 代理 + Discovery-Stub Skills 管家 | Phase 5 | 堵死安全漏斗并打开安全第三方生态 |
| **P3** | Tier-2 厂商手表实机真联调、可选自托管团队中继与本地向量增强 | Phase 4–5 | 面向发烧友与小团队进阶扩张 |

### 下一阶段（Phase 1 启动）可直接认领的工程任务清单（待用户审核本方案后开工）
1. **Task 1.1（桌面壳止血）**：移植 `magpie-hud` 5 层 Win32 无边框透明方案至 `apps/desktop-tauri/src/{lib.rs,win32_chrome.rs}`，支持 `--selftest-chrome` 自动化断言，移除 `"csp": null`，修复 `try_attach_existing_daemon`（`httpPort`）。
2. **Task 1.2（HUD & 侧栏修复）**：更新 `apps/cockpit-ui/src/views/HudView.tsx` 对齐 `hudShowOnlyActive`（默认隐藏 0 活跃态的冷计数器，仅展示活跃芯片与 `DockEnds`），修复 `app.css` 侧栏溢出并暂时默认折叠/收起同质化多宠带直到 Phase 3 焕新。
3. **Task 1.3（SQLite Domain 重建）**：升级 `crates/magpie-core/src/storage.rs` 与 `magpie-contracts`，新建 `projects`、`agent_definitions`、`agent_instances`、`events` 表，打通 `usage_ledger` 增量写入与 `FTS5` 索引，废除死表读写并拆分 `server.rs`。
4. **Task 1.4（受监管启动器与异步索引）**：重构 `magpie-workbench/src/launcher.rs` 为托管生命周期的 `AgentSupervisor`，将 `magpie-scanners` 迁入后台增量扫描任务避免阻塞请求。
5. **Task 1.5（新版 Cockpit 工作台页面）**：拆分 `CockpitApp.tsx`，交付左侧 7 入口 `AppRail`、Dashboard、Project Workspace 与 Session Split View（含检查点回滚、Worktree 管理、真实 Jump 跳转）。
6. **Task 1.6（安全与工程门禁补丁）**：修复 `external_rpc.rs` 的 `HOME` 环境变量泄漏，移除 `truth_corpus_parity.rs:92` 本机硬编码路径，清理仓库内被误跟踪的 `.gradle` 二进制缓存并验证 `magpie-hud` 零退化通过。
