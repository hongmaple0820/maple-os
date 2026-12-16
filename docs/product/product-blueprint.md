# MapleOS 产品总体架构蓝图

> **产品代号**：MapleOS（由 `magpie-deck / 鹊枢 v2.0` 全面重构演进）  
> **定位**：面向 AI 原生开发者与极客的**本地优先（Local-First）、多 Agent 协同工作站与跨端环境操作系统**  
> **作者**：鸿枫 (hongmaple)

---

## 1. 产品定位与愿景

### 1.1 一句话产品定位
**MapleOS 是一个本地优先的 AI Native 多 Agent 协同工作站：以“项目（Project）与任务 DAG”为中枢，统一调度与监管异构 AI Agent 团队、人类会话、工具生态（Skills/MCP/CLI）及多设备算力，并通过极低打扰的桌面 HUD、具身多桌宠与智能 Bot 形成全天候人机协同闭环。**

### 1.2 核心用户画像与真实高频痛点
1. **多 Agent 并行开发者（Solo Builder / AI Native Engineer）**：本机同时运行 Claude Code、Codex、OpenCode、DSH、Antigravity 等 3–6 个 CLI/IDE Agent；痛点在于上下文散落在数十个终端窗口、权限审批打断心流、不知哪个子任务已跑完/卡死、Git 工作区并发相互踩踏。
2. **多机器跨场景极客（多 PC / 家+公司+云开发机）**：家里台式机、公司本、远程 SSH/Tailscale 开发机都在跑长耗时任务；痛点在于离开桌面即失联、手机想看一眼进度/终端或回复授权时缺少安全闭环，手环仅看到截断通知无法直接处置或防误批高危命令。
3. **小团队技术负责人 / AI 工作流构建者**：需要让多个具不同分工与能力的 Agent/Bot（架构、研发、QA 审查、值班通知）围绕同一项目协同交付，并沉淀可回溯的项目记忆、知识库与审计账本。

### 1.3 四重边界划定（MapleOS 不是什么）
| 对比对象 | 常见同类产品局限 | MapleOS 的本质区别 |
| :--- | :--- | :--- |
| **普通 AI 聊天客户端** | 只有线性的聊天框，文件/代码靠复制粘贴，无进程监管与多任务并发 | 以 **Project + Worktree + 受监管 Runtime** 为中心，支持对话 UI 与原生 PTY 终端无缝切换及隐藏 Git Ref 检查点 |
| **普通 Agent 监控面板** | 被动列表+刷新，只看不控，信息密度失衡（如 `0/388` 平铺卡片） | 既能无侵入接管本机既有会话，又能主动创建、委派、暂停、重试多 Agent 任务 DAG，并带 4 态桌面极简 HUD |
| **孤立桌面宠物软件** | 只是在屏幕底部播放静态/随机动画或陪聊的小玩意，与工程工作脱节 | 1:1 映射活跃 Agent/角色实例，零大模型消耗转译工具流、递送真实协作纸飞机、内嵌安全审批微交互 |
| **重云端简单多 Agent 编排器** | 强迫交出所有 API Key 与代码到云端沙箱，黑盒跑完才给结果 | 坚持 **双零干涉**（复用用户本机登录的订阅/CLI 环境，绝不接管 Supplier Key）与 **本地优先 + P2P 端到端加密跨机联动** |

### 1.4 五大核心产品原则
1. **真值诚实铁律**：所有运行态、花费、额度必须标注 `source.kind`；无法证伪永远显示 `unknown` 闭集原因与 `null`/`—`，零伪造运行态或 `$0.00`。
2. **双零干涉与宿主主权**：绝不读写或劫持 Agent 的模型供应商密钥与系统提示词；严格区分「Agent 在哪台机器执行」与「用户在哪台设备观察/控制」。
3. **机械式安全栅栏**：一切跨端审批强制经由单调 `fenceToken` 防重放，高危指令（`rk >= 2`）在手环/群聊通道物理锁死放行，外部插件/网页卡片零越权。
4. **Quiet & High-Craft 信息克制**：默认聚焦「活跃事项与待办决策」，沉睡历史折叠入检索库；主界面零测试/造数按钮。
5. **不抛弃既有插件生态**：保持与 `magpie-hud` 宿主的零降级桥接兼容。

---

## 2. 总体树状信息架构（IA）

吸收 `orca` 极简左侧边栏导航与 `magpie-hud` 桌面伴随层设计，彻底废除原先 8 个平铺 CRUD Tab，确立 **「1 个主工作站导航树（7 大一级节点）+ 2 个桌面常驻空间（HUD + 桌宠舞台）+ 1 套全局命令面板」**：

```text
MapleOS
├── 1. Control Room（总览控制室）          ── 全局活跃 Run/DAG 脉搏、待批队列、实时异常、宿主机胶囊、今日用量摘要
├── 2. Projects（项目中心）                 ── 项目列表（Git 仓 / 普通目录 / 多仓组）
│   └── Project Workspace（单项目工作台）   ── 概览 & 目标 | Worktree 并发舱 | 文件与 Diff | Knowledge & Memory | 规则与技能绑定 | 成果 Artifacts
├── 3. Sessions（统一会话工作区）           ── 活跃会话（置顶）/ 历史库检索（AI Vault）
│   └── Session Split View                  ── Structured Chat UI <-> 原生 PTY 终端 | 检查点回滚 | 关联 Task 与 Artifacts
├── 4. Agents & Collab（Agent 与编排中心）  ──
│   ├── Agent Registry（定义模板库）        ── 角色、系统规范、默认 Runtime/能力、允许工具集
│   ├── Live Instances（运行实例池）        ── CPU/RAM、所属宿主、当前绑定 Session/Task、暂停/重启/日志
│   └── Collab Graph（多 Agent 编排视图）   ── Run 管理、Task DAG 拓扑图、Dispatch 信箱（Mailbox）、Decision Gate 审批
├── 5. Bots & Automations（智能 Bot 中心）  ──
│   ├── Bot Roster                          ── 独立灵魂（SOUL.md）/ 记忆（MEMORY.md）/ 绑定的 Project 与 Agent
│   ├── Channels                            ── 企业微信/微信客服、QQ (OneBot/官方)、Slack、GitHub、Linear、Webhook、B站弹幕隔离
│   └── Automations                         ── Cron/RRULE 定时任务、事件触发器、预检脚本（--precheck）与执行日志
├── 6. Capabilities & Extensions（能力与扩展）──
│   ├── Skills 库                           ── 版本随行发现存根 + 多 Agent 自动同步安装
│   ├── MCP & CLI 网关                      ── 11 家 CLI 配置统一管理 + Zero-Secret HTTP MCP 代理 + 本机 CLI 检测
│   └── Plugin & PetPack 中心               ── 权限门控外部插件、沙箱面板槽、透明 PetPack 皮肤市场
├── 7. Devices & Mesh（多设备与穿戴中心）   ── 本地主宿主 / SSH / Tailscale 远端节点、配对二维码、手机状态、Tier-1/2 手环策略与离线同步队列
├── [Bottom Utility Cluster]                ── 通知中心（Inbox & DND） | 用量账本与 3D 交接小票 | 系统设置（HUD / 桌宠 / 热键 / 安全）
└── [Ambient Desktop Surfaces]              ── Maple HUD（4 态悬浮条） + Maple Pet Stage（多宠协作舞台） + 全局 Cmd/Ctrl+K 命令面板
```

---

## 3. 八大核心子系统详细设计

### 3.1 Agent Center（严格三元分离模型）
彻底纠正旧版把“Agent 目录/进程/会话”混为一谈的问题，强制分离三个概念：
- **`AgentDefinition`（静态能力定义模板）**：描述“谁来干、擅长什么”。包含 ID、名称、角色（Architect / Coder / Reviewer / Researcher / Ops）、头像与桌宠形象绑定、首选 `AgentRuntime` 适配器（如 `claude-code`、`codex`、`opencode`、`dsh`、`gemini-cli`）及可选启动偏好（仅透传 model slug/thinking effort 给宿主 CLI，不存 Key）、允许绑定工具域（Skills/MCP 白名单）、默认权限等级（`ask` / `accept-edits` / `auto`）及资源上限（超时、最大嵌套深度）。可导出为模板在多项目间复用。
- **`AgentInstance`（动态运行实例）**：描述“正在哪台设备上跑着的物理载体”。绑定特定 `AgentDefinition`、所属 `Device/Host`、工作路径/Worktree、PID / PTY Handle / Session 通道、实时状态（`starting | working | waiting_approval | idle | paused | errored | stopped`）、内存/耗时/Token 消耗实时指标、实时日志流。支持独立控制：`Pause`（挂起/冻结派发）、`Resume`、`Restart`、`Terminate`（连带回收子实例树与工作区锁）。
- **`Task`（可执行工作单元）**：描述“要完成的某件具体事”，可被动态派发给不同的 `AgentInstance`（支持失败重试换绑其他实例），不与特定进程生死绑定。

### 3.2 Session Center（统一会话系统）
每个会话拥有强一致的归属图谱：`Session -> (Owner User, Project, Workspace/Worktree, AgentDefinition + AgentInstance, Runtime/Model Tag, Parent Session)`。
- **双模统一工作区**：支持的 Agent（如 Codex、DSH、Claude、OpenCode）在同一窗格顶部一键切换 **Structured Chat 视图**（结构化工具折叠、行内代码 Diff 审阅、时间线检查点一键回滚）与 **Native PTY 终端视图**（完整 ANSI 彩色输出、`Ctrl+C` 中断、快捷键条）；纯终端/只读扫描类会话以最清晰的证据视图展示来源路径与跳转按钮。
- **完整资产挂载**：每个会话自动关联其上下文来源、ToolCalls 审计流水、产生的 Artifacts（补丁/报告/截图）及恢复凭据（Resume ID / 进程快照）。
- **轻量检索与归档（告别 388 卡顿）**：引入增量索引与全文检索（`FTS5`），列表默认分为 **活跃中（Working/Waiting）**、**今日最近** 与 **已归档** 折叠区，支持一键从历史会话派生新任务。

### 3.3 Project Center（项目与上下文中枢）
项目是 MapleOS 组织的最高业务锚点，支持 **单 Git 仓库**、**普通非 Git 文件夹** 与 **多仓库关联组（Project Group）**：
- **上下文隔离与共享**：每个项目维护专属目录边界（未授权路径不可越界读写）、项目级 **Knowledge & Memory**（架构文档、约定规范 `AGENTS.md` / `MEMORY.md` 的索引）、专属绑定 `AgentDefinition` 编队、项目级 MCP 服务器与 Skills、项目级预算预警阈值。
- **Worktree 并发引擎**：直接复用 `magpie-workbench` 的 Git Worktree 与隐藏 Git Ref 快照，让同一项目下的多个 Agent 在互不冲突的独立分支目录并行改代码，并由项目面板统一浏览所有 Worktree 的 Diff 状态、PR/CI 状态与成果物（Artifacts）。

### 3.4 Multi-Agent Collaboration（真实可控的编排内核）
绝不做空壳展示，借鉴 `orca` 已验证的 SQLite 事务编排原语，在 Rust `magpie-core` 中建设原生轻量编排引擎：
- **核心协作对象**：**`Run`**（目标+全局共享上下文锚点+协调者收件箱） → **`Task`**（带依赖图 `deps` 的可执行项） → **`Dispatch`**（单次派发执行契约与终端/实例绑定） → **`Mailbox`**（点对点与组播 `@all` / `@idle` / `@role` 可靠投递箱，带去重确认） → **`DecisionGate`**（人工或协调者阻塞决策门）。
- **六大内置协作模式**（对应不同拓扑预设）：
  1. **Manager / Worker**：主 Agent 拆解任务并动态调度多名 Worker 并行执行，汇总验收；
  2. **Planner / Executor**：先由规划节点产出结构化 Plan 经 `DecisionGate`（人类确认）后，再由低延迟执行节点逐项落实；
  3. **Research / Review（作者-审查隔离）**：实现与审查强制分属不同 `AgentInstance`，禁止同上下文自批；
  4. **Parallel Agents（Map-Reduce）**：多 Agent 在各自独立 Worktree 并发探索或批量修补，收敛节点聚合 Diff 与测试报告；
  5. **Pipeline**：A 的交付 Artifact（如方案/测试集）自动作为下游 B 的初始输入上下文触发流转；
  6. **Human-in-the-loop**：关键节点（高危发布、不可逆合并、架构分叉）自动挂起进入 `blocked` 状态并向 HUD / 桌宠 / 手机 / 手环派发带上下文摘要的审批单。
- **Team vs Swarm 模型取舍与实现成本评估**：
  - *Agent Team（固定角色编制、显式 DAG 依赖与共享项目目标）*：**作为主推默认模型**，状态确定、易在 Control Room 可视化追踪与暂停、Token 浪费极低；
  - *Agent Swarm（同质化群体动态抢单/广播自治）*：仅作可选“并发盲测/全仓大扫”高级模式，强制设置全局最大并发数、嵌套深度上限（默认 <= 3）与 Token 熔断阈值防止失控烧钱。

#### 多 Agent 协作运行流程与状态机

```mermaid
flowchart TD
    U["用户或 Bot 提交项目目标"] --> R["创建 Run 与总控协调者 (Coordinator)"]
    R --> D["拆解为 Task DAG (含 deps 前置依赖)"]
    D -->|"依赖全部 Completed"| S["Task Scheduler 变为 ready"]
    S -->|"分配目标设备与 AgentInstance + 独立 Worktree"| DP["生成 Dispatch 投递任务指令与前置上下文"]
    DP --> W["Worker Agent 执行 (上报实时工具与阶段事件)"]
    W -->|"遇到高危工具 / 分叉决策"| G["DecisionGate / Approval 挂起为 blocked"]
    G -->|"人类在 PC/HUD/手机/手环批复 (fenceToken 原子消卡)"| W
    W -->|"发送 worker_done + 交付 Artifact"| M["写入 Coordinator Mailbox 并唤醒协调者"]
    M -->|"验收失败 / 超时"| RT["自动重算依赖或重派 retry_of (带失败上下文)"]
    M -->|"全部 DAG 收敛"| OUT["生成交接报告与隐藏 Git Ref 汇总, Run 完结"]
```

```mermaid
stateDiagram-v2
    [*] --> pending : 创建任务
    pending --> ready : 全部 deps 已完成
    pending --> blocked : 上游依赖失败 / 等待门控
    ready --> dispatched : 创建 Dispatch 并绑定 AgentInstance
    dispatched --> blocked : 触发 DecisionGate / 人工审批
    blocked --> ready : 门控解决且未绑定实例
    blocked --> dispatched : 原实例恢复继续执行
    dispatched --> completed : 收到 worker_done(succeeded) 且验收通过
    dispatched --> failed : 超时 / 进程崩溃 / 验收驳回
    failed --> ready : 用户或 Coordinator 触发重试 (retry_of)
    completed --> [*]
```

### 3.5 HUD Center（工作站实时哨兵与快速控制入口）
- **多视图聚焦模式**：默认全局视图（仅显示活跃运行/等待审批的引擎芯片），支持一键锁定筛选为 **当前 Project HUD**、**当前 Run/Collab 协作进度条** 或 **单 Agent Spotlight**。
- **4 形态自由无缝切换**：`bar`（顶部/底部自适应药丸）、`notch`（双翼刘海屏岛）、`dock`（贴左右屏边自动变形竖条）、`orb`（星环双圈浮标）。
- **核心高价值交互（融合两大参考精华）**：
  - **5 层真无边框透明渲染**：彻底消灭实色标题栏与闪烁；
  - **边缘呼吸流光**：按最紧迫额度状态变色，有工作时加速，新告警触发定向脉冲；
  - **`DockEnds` 胶囊收容 + `FadeRing`**：新告警/完成消息弹出 `3s/5s` 后自动平滑缩入边缘 `待批(Head)` / `消息(Tail)` 胶囊，不挡视线亦不丢失；
  - **真纸飞机 `FlightLayer`**：真实订阅编排消息 `agent.communication`，在芯片之间实时起飞/降落/受阻坠落；
  - **全量内联处置**：支持多题互动提问、计划审批批注、Diff 预览、一键 `Alt/Ctrl+Alt+Shift+1..9` 无失焦批复与一键跳转精确 IDE/终端窗口。
- **严格真值一致性**：HUD 所有数字与颜色 100% 订阅 Rust `EventBus` 快照流，绝不使用本地假时钟或占位数据。

### 3.6 Desktop Pet（自然交互层与多宠编队）
- **从“孤立摆件”升级为“工作站具身代理”**：
  - **1:1 角色绑定与按需唤醒**：常驻 1 只总管主宠「小鹊」（汇报全局待办、交接小票与跨机态势），其余伴随宠**仅在对应 AgentInstance 活跃或归属常用工作台时现身**，拥有鲜明角色识别徽章、专属配色与名字（彻底废除“羽伴”通用名）。
  - **无 Token 损耗事件导演**：直接订阅 `agent.tool.*`、`task.*`、`approval.*` 事件流，用类似 `dsh-pet` 的确定性规则口语转译工具动作为气泡（严格脱敏参数），支持 `1.5s` 完工静默沉降、点击气泡直达审批或跳转会话窗口。
  - **双模渲染与零开销退让**：内置超轻矢量换肤组件（清晰锐利，空闲 `0 fps`）并原生兼容 `PetPack v1`（VP9-Alpha `.webm` / HEVC `.mov` 解码 LRU 缓存）；Rust 主进程级鼠标穿透租约与无钩子游标轮询 + Windows `SHQueryUserNotificationState` / `GetLastInputInfo` 检测到全屏游戏或人离开立即静音停帧让权。
- **四端联动闭环（Agent × HUD × Pet × Bot）**：
  - Agent 请求高危操作 → HUD `Head` 胶囊脉冲 + 对应桌宠举起警告牌 + 手机推送 + 手环震动（锁止批准仅允许拒绝）；
  - Bot 在企微收到用户群外指令启动任务 → 小鹊拆出信封并在工作台开启 Run → 纸飞机从主宠飞向 Coder 分身宠；
  - 任务全部完成且用户刚解锁屏幕回座 → 小鹊递出可拖拽保存的「3D 热敏交接小票」。

### 3.7 Bot Center（具备身份、记忆、工具的智能协作实体）
**核心结论**：Bot 绝不能只是聊天命令转发器，而必须作为**绑定特定频道与职责、具备持久化记忆、可委托 Agent 干活的智能协作前台**。

#### Bot / Agent / Session / Task 四者严格边界表
| 实体 | 核心职责 | 生命周期与载体 | 权限边界 |
| :--- | :--- | :--- | :--- |
| **Bot** | **外部世界/IM 渠道入口与自主值守管家**（拥有独立 `SOUL.md` 人设与 `MEMORY.md` 记忆，负责多渠道交互、消息去噪、定时巡检、汇报、触发工作） | 长期常驻于 `Bot Center`，可 1 对多绑定 Project 与 Channel | 严格频道鉴权 + 默认遵循安全策略；高危操作不能仅凭群聊触发，须升级转入受控审批流 |
| **Agent** | **具体领域的专业生产力核心**（定义 `AgentDefinition` 与运行时实体 `AgentInstance`） | 按项目或任务调度启停（绑定本地 CLI 或受管 Runtime） | 受限于所属 Project 目录边界与授予的工具/MCP 白名单 |
| **Session** | **一次具体的上下文交互与执行容器**（连接人与 Agent、或 Bot 与 Agent 的完整对话与终端记录） | 随一次话题/工作周期创建、休眠、恢复或归档 | 隔离于特定 Project / Worktree |
| **Task** | **可追踪、可拆解、可重试、带依赖与验收标准的原子工作项** | 随 Run 编排流转（`pending -> ready -> dispatched -> completed`） | 明确唯一持有 `Dispatch` 与超时/门控契约 |

- **Bot Center 核心能力**：多 Bot 管理与预设模板、频道矩阵（企业微信/微信客服、QQ OneBot/官方、Slack、GitHub、Linear、Webhook、B 站私信/严格隔离的直播弹幕舞台）、基于 Cron/事件的 Automations（含预检命令行）、以及清晰的调用审计。

### 3.8 Multi-Device（系统级跨设备协同）
- **严格区分「执行宿主机 (Execution Host)」与「展示/控制端 (Display Client)」**：
  - 任意 **PC 节点（本地桌面 / 家或公司台式机 / 无头 `magpie-deckd` / SSH 目标机）** 才是真实持有项目文件、Git Worktree、Agent 进程与本地 PTY 的 **Execution Host**；
  - **另一台 PC 桌面端（Mesh 主控聚合）、Web 端、Flutter 手机端、以及各品牌手表/手环** 默认作为安全的 **Control & Display Client**，通过 P2P/Tailscale/Relay 端到端加密通道远程查看真实状态、批复低危审批、看流式终端与 Diff、或向目标 Host 发送启动/编排请求。
- **跨设备关键机制**：Ed25519 设备身份 + X25519 E2EE 握手 + TOFU 固定指纹 TLS；单主机多机聚合视图（主控 PC 可像 `MobileDesktopRelay` 一样代手机中继所有配对节点）；离线本地持久化草稿与动作队列；基于 `epoch + seq` 的断点快照重同步与 `fenceToken` 冲突仲裁（详见技术架构文档）。

---

## 4. 功能全景地图与 MVP（Phase 1）收敛范围

为杜绝以往“摊大饼导致全线半成品”的翻车历史，严格收紧 **MVP（首个可日常主力使用的桌面 GA 版本）** 边界：

| 模块 | MVP（v2.1 桌面主力闭环）必须完整交付 | 后续阶段逐步放开（Phase 2–5） |
| :--- | :--- | :--- |
| **Win32 壳与窗口** | Tauri 2 + `magpie-hud` 5 层无边框真透明（**彻底消灭白条**）、单窗或紧凑可控舞台、全局热键、精确跳转 IDE/终端、`AppUpdater` | macOS/Linux 全功能对等（`NSPanel` / Wayland Layer-Shell） |
| **核心工作站 IA** | 新一代左侧栏 + Dashboard + **Project Center** + **Unified Session Workspace**（Chat/PTY 双切 + 检查点/Worktree）+ **Agent Center**（定义/实例分离） | 跨仓 Multi-Repo Project Group、完整 AI Vault 全文检索 |
| **真值与用量** | `magpie-truth` + 增量异步索引（告别 `server.rs` 阻塞重扫与 388 全表泛滥）+ **真正启用 `usage_ledger` SQLite 增量入库** | 消费趋势深度归因、团队配额分摊 |
| **多 Agent 协作** | —（MVP 专注单/并行多 Agent 稳定监控与受监管单任务执行，允许手建多个 Worktree 会话并发） | **Phase 2 完整交付**：`Run + Task DAG + Dispatch + Mailbox + DecisionGate + Collab Graph` |
| **HUD & 桌宠** | 4 态自适应 HUD（默认仅显示活跃引擎、`DockEnds` 收容）+ 精简且区分身份的向量桌宠（`0 fps` 空闲 + 真实跳转与工具口播） | **Phase 3 完整交付**：WebGPU SDF 流光、真 `FlightLayer` 编排纸飞机、`PetPack v1` 高阶演绎 |
| **Bot & 扩展** | 保持插件 SDK 与权限修复（不再泄漏 `HOME`）；IM/MCP/Skills 暂保持清晰目录或基础开关 | **Phase 3/5 交付**：完整 Bot Center（`SOUL.md`/`MEMORY.md`+多渠道+Cron）、统一 MCP/Skills 中心与隔离插件 `<webview>` |
| **多设备 & 穿戴** | 保留 `magpie-mesh` 安全底座并对已知漏洞做安全止血，不强撑虚假多机全量同步 | **Phase 4 交付**：持久化移动端 Mesh、离线队列/重同步、`epoch+seq` 冲突控制与穿戴 Tier-1/2 实机完善 |
