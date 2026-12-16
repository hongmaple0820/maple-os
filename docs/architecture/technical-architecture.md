# MapleOS 技术架构设计方案

> **目标演进**：将现行 `magpie-deck`（14 Crate Rust 工作区 + Tauri 2）从“3,342 行单体 God-File 监控后台 + 破损 Win32 壳”重构为**分层清晰、本地优先、可扩展的 AI Native 多 Agent 工作站内核**。  
> **作者**：鸿枫 (hongmaple)

---

## 1. 技术栈深度评估与最终选型决策

对候选技术结合 MapleOS 现有资产、`agent-hud-open` 与 `orca` 的实战得失进行客观取舍，绝不堆砌冗余组件：

| 技术领域 | 评估对象 | 推荐度 | 适用范围 | 核心采用/否决原因 | 替代方案 | 主要风险 | 维护成本 |
| :--- | :--- | :---: | :--- | :--- | :--- | :--- | :--- |
| **桌面原生壳** | **Tauri 2 + Rust (配 5 层 Win32/AppKit 适配)** | ★★★★★ | PC 桌面主壳 + 透明 HUD/Pet | 复用现有 Rust 核心同进程零 IPC 损耗；安装包仅 ~5–6 MB（对比 Electron `dsh-pet` 340 MB / `orca` 200+ MB） | Electron (`orca`/`Coopanion`) | `tao` 的 Win32 `apply_diff` 会覆盖无边框样式，需移植 `magpie-hud` 5 层 Win32 守护 | **低** |
| **桌面/Web 前端** | **React 18 + Vite 6 + TypeScript (SPA)** | ★★★★★ | 桌面端 WebView、嵌入式 Web 远控、插件面板 | 已在 `cockpit-ui` 落地，与 Tauri `frontendDist` 和静态 Web Server 天然匹配，支持零延迟本地路由 | Next.js（SSR 对本地桌面壳冗余） | 缺少组件约束时易写出 1,379 行巨石文件，需拆分 Feature 目录与引入 ESLint/Oxlint 规则 | **低** |
| **UI 设计系统** | **Tailwind v4 + Radix / shadcn 风格原子层 + Obsidian/Ceramic Tokens** | ★★★★☆ | 桌面 Cockpit、HUD、Web 远控 | 结合 `magpie-hud` 的 Obsidian/Ceramic 质感与 `orca` 的安静 Monochrome 规则与无障碍原语 | 纯手写散装 CSS（易出现侧栏溢出、按钮换行等回归） | 需迁移现有 `tokens.css` 避免破坏既有风格与 `hud.css` | **低-中** |
| **核心微内核** | **Rust Cargo Workspace (Domain-Modular Crates)** | ★★★★★ | 本地守护进程 `magpie-deckd` & Tauri 内核 | 安全、低内存、强类型；已有 `magpie-contracts`/`truth`/`delivery`/`workbench`/`mesh` L1/L2 真核 | Node.js Daemon (`magpie-hud` / `orca`) | 编译时间较长，需拆解 `magpie-core/server.rs` 消除单文件编译热点 | **中** |
| **HTTP / WS 网关** | **Axum 0.8 + Tokio** | ★★★★★ | 本地 Loopback API/SSE + Mesh WSS 控制面 | 已成熟运行于 `magpie-core`，支持 WebSocket 升级、SSE 广播、流式中间件校验 | actix-web / gRPC | 需拆分成路由子模块 + 统一鉴权 Extractor | **低** |
| **本地数据库** | **SQLite WAL + `rusqlite`（含 FTS5 + 迁移器）** | ★★★★★ | 本机全量核心状态、DAG、事件日志、账本与全文索引 | 已有 `rusqlite`（内嵌编译零依赖）；比 `sqlx` 编译更轻且无需运行时异步池开销，适合单机高并发 WAL + `IMMEDIATE` 事务 | `sqlx`（编译期需连库或离线宏清单，同步工作负载不如 `rusqlite` 直爽） | 禁止跨请求阻塞全表扫描，大字段/Artifact 须放文件系统仅存元数据 | **低** |
| **云端协作库** | **PostgreSQL（仅限 Phase 4/5 可选团队中继/云目录）** | ★★★☆☆ | 云端中继目录、团队共享 Bot 审计（可选自部署） | MVP/个人多机完全 P2P 直连（Tailscale/LAN），无需强制中心数据库 | SQLite（仅单机足够） | 若过早强制引入会破坏本地优先隐私承诺并增加运维负担 | **中（延后）** |
| **实时与事件总线** | **Rust `SQLite EventLog` + `tokio::broadcast`（不引入 Redis）** | ★★★★★ | 内核模块间联动、UI SSE、多设备增量重放 | 本地工作站单机场景引入 Redis Streams 属于过度设计；`SQLite append-only + broadcast` 兼具持久化防丢、序号重放与微秒级内存扇出 | Redis Streams | 高频流式日志（如终端字节流）走 RingBuffer 旁路，不落 `EventLog` 表防止写放大 | **低** |
| **知识与会话检索** | **SQLite FTS5 + 可选本地 Vector (Phase 5 Qdrant/sqlite-vec)** | ★★★★☆ | 会话历史检索、项目 Knowledge、Bot `MEMORY.md` | FTS5 零外部进程即可毫秒检索代码/路径/对话；语义向量索引延后到 Phase 5 作为可选能力 | Qdrant / pgvector（独立进程过重） | 须设增量游标防重复全盘解析 | **低** |
| **大文件/跨端同步** | **自研 E2EE v2 WSS + Content-Addressed Blob Chunking** | ★★★★☆ | 多 PC / 手机同步历史、Diff、Artifact、配对 | 直接复用并升级 `magpie-mesh` 现有 Ed25519+pinned-TLS 信道；WebDAV 无法支持 PTY 流、实时审批栅栏及精确冲突控制 | WebDAV / 第三方云盘 | 需实现断点传片、`Outbox` 队列与 `epoch+seq` 重同步 | **中** |
| **移动端** | **Flutter 3.27+ (已打包可出 APK)** vs **Expo React Native** | ★★★★☆ | Android / iOS / 穿戴通知与 Tier-2 桥接 | **保留 Flutter 3.27+**：`apps/mobile-flutter` 已具备 `xterm`/`local_auth`/`mobile_scanner`/Android 原生 Service 与可编译 Release APK，推翻转 RN 属纯沉没成本浪费 | Expo React Native (`orca` 用其配 Web Bundle) | 必须补齐安全持久化存储（`flutter_secure_storage`+SQLite）及真机 Wear SDK 对接 | **中** |

---

## 2. 六层系统总体架构与模块通信契约

```mermaid
flowchart TB
    subgraph ClientLayer["1. Client Layer (表现与交互终端层)"]
        C_DESK["PC Desktop Cockpit (Tauri 2 + React 18)"]
        C_HUD["Ambient HUD (5层Win32无边框 + WebGPU/CSS流光 + DockEnds)"]
        C_PET["Desktop Pet Stage (1:1绑定分身 + 矢量/PetPack + 穿透租约)"]
        C_WEB["Web Client (同源 React 编译产物)"]
        C_MOB["Mobile & Wear (Flutter + Tier-1 RemoteInput + Tier-2 Vela/Huawei/Watch)"]
    end

    subgraph AppLayer["2. Application Layer (业务应用服务域)"]
        A_PROJ["Project & Worktree Service"]
        A_SESS["Session & Split-View Service"]
        A_AGENT["Agent Definition & Instance Registry"]
        A_COLLAB["Collab Orchestrator (Run / Task DAG / Mailbox / Gate)"]
        A_BOT["Bot Center & Automation Scheduler"]
        A_DEV["Device, Mesh & Wearable Sync Manager"]
        A_EXT["Skill / MCP / Plugin v2 Manager"]
    end

    subgraph RuntimeLayer["3. Core Runtime Layer (核心微内核域)"]
        R_SUP["AgentSupervisor (受监管进程 / PTY / Heartbeat / 退出码)"]
        R_ADAPT["Unified AgentRuntimeAdapter Trait"]
        R_BUS["Unified EventBus (持久 SQLite EventLog + tokio::broadcast)"]
        R_APPROVE["ApprovalGate (单调 fenceToken + rk>=2 硬件/IM 熔断闸)"]
        R_PERM["Permission & Policy Guard (项目边界 / Zero-Secret Proxy / Sandbox)"]
        R_USAGE["Incremental Indexer & Usage Ledger Engine"]
    end

    subgraph IntegrationLayer["4. Integration Layer (外部适配与协议集成层)"]
        I_CLI["CLI / Hook / Protocol Adapters (Claude, Codex, DSH, OpenCode, Gemini, Qwen...)"]
        I_MCP["11-Agent MCP Manager + HTTP Zero-Secret Stdio Bridge"]
        I_IM["IM Connectors (企微/客服, QQ OneBot/官方, B站, Slack, GitHub, Webhook)"]
        I_PTY["native portable-pty + git2/git CLI (Worktree & Hidden Ref)"]
    end

    subgraph DataLayer["5. Data Layer (本地优先持久化层)"]
        D_SQL["SQLite WAL (领域模型 + DAG + Usage Ledger + EventLog + FTS5)"]
        D_FS["Workspace Files & Markdown Memory (SOUL.md / MEMORY.md / Knowledge)"]
        D_BLOB["Content-Addressed Artifact Store & PetPack Cache"]
        D_SEC["OS Keychain / Windows DPAPI + Win32 DACL 凭据库"]
    end

    subgraph SyncLayer["6. Sync & Collaboration Layer (跨端同步与远控层)"]
        S_ID["Device Identity & Revocation Registry (Ed25519 + X25519 E2EE v2)"]
        S_MESH["P2P Mesh Transport (mDNS + Tailscale + Pinned-TLS WSS)"]
        S_RELAY["Outbox Sync Queue & Epoch+Seq Replay Engine"]
        S_EXEC["Execution Host vs Display Client Authority Router"]
    end

    ClientLayer <-->|"Tauri IPC / Loopback Bearer HTTP+SSE+WS"| AppLayer
    AppLayer <-->|"Rust 异步 Trait 调用 + 事务提交"| RuntimeLayer
    RuntimeLayer <--> IntegrationLayer
    RuntimeLayer <--> DataLayer
    AppLayer <--> SyncLayer
    S_MESH <-->|"E2EE v2 帧 / 审批仲裁 / 流式 PTY"| C_MOB
```

### 2.1 模块间通信协议边界
- **PC WebView ↔ Tauri Rust Shell**：通过最小化 Tauri `invoke` 命令与事件（`stage_ipc`, `win32_bounds`, `hotkey_action`），业务 API 统一走 `127.0.0.1` Bearer 鉴权 HTTP/SSE/WS（`Host`/`Origin` 强校验），保证 **Web 远控与桌面 UI 100% 复用同一 API 契约**。
- **Core Runtime ↔ 外部插件 (`magpie-plugin-host`)**：`stdio-jsonrpc` 子进程通信 + 剥离环境变量（严禁继承 `HOME`/`USERPROFILE`/`daemon.token`）+ Job Object 进程组托管。
- **Core Runtime ↔ 远端设备 (`magpie-mesh`)**：基于 X25519 密钥交换导出会话密钥的 E2EE v2 WSS 信道，多路复用控制 RPC 与二进制 PTY/Blob 流。

---

## 3. 统一 Agent Runtime 抽象层 (`AgentRuntimeAdapter`)

彻底解决不同 Agent 工具（DSH、Codex、Claude Code、OpenCode、Antigravity、纯只读客户端）能力参差不齐的问题，引入声明式能力协商（借鉴 `agent-hud-open` 的 `PerOs<Support<T>>` 与 `orca` 的宿主能力握手）：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeCapabilities {
    pub can_spawn_managed: bool,        // 能否由 MapleOS 托管拉起进程
    pub can_pause_resume: bool,         // 能否挂起与恢复会话
    pub supports_structured_chat: bool, // 是否提供结构化对话流 (非仅裸终端)
    pub supports_bidirectional_ask: bool,// 能否同步阻塞接收人类审批决策
    pub supports_subagents: bool,       // 是否暴露子 Agent 树与委派事件
    pub truth_precision: TruthSourceKind, // Events | Tap | Transcript | Registry | Mtime
    pub has_reliable_usage: bool,
}

#[async_trait]
pub trait AgentRuntimeAdapter: Send + Sync {
    fn runtime_id(&self) -> &'static str;
    fn capabilities(&self) -> RuntimeCapabilities;

    async fn create_instance(&self, spec: &SpawnInstanceSpec) -> Result<AgentInstanceHandle, RuntimeError>;
    async fn start(&self, handle: &AgentInstanceHandle) -> Result<(), RuntimeError>;
    async fn stop(&self, handle: &AgentInstanceHandle, graceful_ms: u64) -> Result<(), RuntimeError>;
    async fn pause(&self, handle: &AgentInstanceHandle) -> Result<(), RuntimeError>;
    async fn resume(&self, handle: &AgentInstanceHandle) -> Result<(), RuntimeError>;

    async fn create_or_resume_session(&self, req: SessionInitReq) -> Result<SessionRef, RuntimeError>;
    async fn send_message(&self, session: &SessionRef, msg: OutboundPrompt) -> Result<DeliveryReceipt, RuntimeError>;
    async fn subscribe_events(&self, session: &SessionRef) -> Result<EventStream, RuntimeError>;
    async fn resolve_approval(&self, ask_id: &str, decision: DecisionPayload) -> Result<(), RuntimeError>;

    async fn fetch_logs(&self, handle: &AgentInstanceHandle, cursor: u64) -> Result<LogSlice, RuntimeError>;
    async fn collect_artifacts(&self, session: &SessionRef) -> Result<Vec<ArtifactDescriptor>, RuntimeError>;
    async fn cancel_or_timeout(&self, handle: &AgentInstanceHandle, reason: &str) -> Result<(), RuntimeError>;
}
```

### 3.1 各主流 Agent 能力分级与降级策略
| Agent Runtime | 启动托管 | 结构化对话 | 双向审批控制 | 真实阶段/状态 | 差异化降级策略 |
| :--- | :---: | :---: | :---: | :--- | :--- |
| **DSH (DeepSeek Harness)** | ✔ (PTY/Cordis) | ✔ | ✔ (`AbortSignal` 竞速) | `Events`/`Tap` (`verified=true`) | 全能力一等公民 |
| **Codex CLI / App-Server** | ✔ (`app-server` stdio + PTY) | ✔ | ✔ (JSON-RPC) | `Transcript` (`verified=true`) | 通过 `app-server` JSON-RPC 队列注词与接管 |
| **Claude Code** | ✔ (`claude` PTY + Hooks) | ✔ | ⚠️ (当前为观察回调，需升级同步 Hook) | `Registry` + `Transcript` | 升级 Hook 脚本支持同步 stdin/stdout 放行；无同步时降级为观察卡片 + 一键跳回终端 |
| **OpenCode / MiMo / Gemini / Qwen** | ✔ (Headless/PTY) | 部分 | ⚠️ (Observer/CLI) | `SQLite`/`Transcript` | 使用观察者插件流 + `PtySupervisor` 接管控制 |
| **Cursor / Antigravity / Cline 等 20+ 工具** | 窗口跳转/附加 | ✘ | ✘ | `Mtime` (`unknown` 强制标注) | **严守诚实红线**：UI 明确标识「被动观测 · 仅跳转窗口」，绝不假冒可远程暂停或伪造运行态 |

---

## 4. 统一版本化事件系统 (`EventBus v2`)

废除原 `magpie-core/src/event_bus.rs` 易丢消息的 39 行 `tokio::broadcast(256)` 内存通道，构建 **「持久写前日志 (SQLite `events`) + 内存低延迟扇出 (`broadcast`) + 游标增量重放」** 引擎。

### 4.1 标准事件信封与核心事件集
```json
{
  "eventVersion": 2,
  "seq": 10492,
  "eventId": "evt_01J...",
  "type": "agent.tool.started",
  "occurredAtMs": 1796874972295,
  "hostId": "device_home_pc",
  "projectId": "proj_mapleos",
  "idempotencyKey": "inst_claude_1:turn_12:tool_04",
  "payload": { "agentInstanceId": "...", "sessionId": "...", "toolName": "edit", "redactedTarget": "win32_chrome.rs" }
}
```
核心全集事件严格统一：`agent.created`、`agent.started`、`agent.status_changed`、`agent.message.created`、`agent.tool.started`、`agent.tool.completed`、`session.created`、`session.updated`、`task.created`、`task.started`、`task.completed`、`task.failed`、`project.updated`、`bot.message_received`、`device.connected`、`device.disconnected`、`approval.required`、`approval.resolved`。

### 4.2 幂等、持久化与消费分发契约
- **幂等防重**：通过 `(host_id, idempotency_key)` 唯一索引拒收重复投递。
- **高频流旁路**：`PTY` 字节流保留在 `magpie-workbench` 的 2 MiB `RingBuffer`（不写入 `events` 表，防止 SQLite 膨胀），仅生命周期与控制事件持久化（默认保留 7 天 / 上限 50,000 条定期按页裁剪）。
- **消费者矩阵**：
  - **Cockpit / Web / Mobile UI**：连接 SSE `/api/events?since_seq=...`；若内存广播落后 (`RecvError::Lagged`) 自动回落查询 SQLite `events WHERE seq > last_seq` 无缝补帧；
  - **HUD & Pet Stage**：仅订阅轻量投影（状态变更、工具口播、Paper-Plane 通信、待批计数），空闲时零唤醒；
  - **Bot Center & Automations**：按 `projectId` / `eventType` 过滤器订阅触发外部通知与后续任务；
  - **Multi-Device Sync**：使用独立每设备 `synced_seq` 水位线驱动 `Outbox` 增量打包发送。

---

## 5. 统一核心数据模型（24 实体规范）

```mermaid
erDiagram
    User ||--o{ Device : "owns"
    User ||--o{ Project : "manages"
    Project ||--o{ AgentDefinition : "binds"
    Project ||--o{ Session : "scopes"
    Project ||--o{ Workflow : "runs"
    Project ||--o{ Memory : "retains"
    Project ||--o{ Skill : "enables"
    Project ||--o{ MCPServer : "configures"
    AgentRuntime ||--o{ AgentDefinition : "powers"
    AgentDefinition ||--o{ AgentInstance : "spawns"
    Device ||--o{ AgentInstance : "hosts"
    AgentInstance ||--o{ Session : "executes"
    Session ||--o{ Message : "contains"
    Session ||--o{ ToolCall : "invokes"
    Session ||--o{ Artifact : "produces"
    Workflow ||--o{ Task : "orchestrates"
    Task ||--o{ TaskDependency : "depends_on"
    Task ||--o{ AgentAssignment : "dispatched_via"
    AgentInstance ||--o{ AgentAssignment : "owns"
    AgentInstance ||--o{ AgentCommunication : "sends_receives"
    Task ||--o{ Approval : "gates"
    Bot ||--o{ BotChannel : "connects"
    Bot }o--|| Project : "watches"
    Bot }o--o| AgentDefinition : "delegates_to"
    Event ||--o{ Notification : "triggers"
    Approval ||--o{ AuditLog : "records"
```

### 5.1 24 个核心实体精简契约表
| 实体 | 核心关键字段 | 存储与同步说明 |
| :--- | :--- | :--- |
| `User` | `id`, `handle`, `display_name`, `created_at` | 本地主档（多用户协作时映射认证 ID） |
| `Device` | `id`, `user_id`, `name`, `role (host|client)`, `pubkey_ed25519`, `tls_fp`, `route_kind`, `last_seen_ms` | 持久化于本地 `devices` 表，跨配对节点共享 |
| `Project` | `id`, `name`, `root_path`, `repo_kind (git|folder|group)`, `default_branch`, `rules_path`, `budget_usd` | 第一等工作区实体，提供路径沙箱围栏 |
| `AgentDefinition` | `id`, `project_id`, `name`, `role`, `runtime_id`, `system_notes`, `pet_skin`, `tool_policy_json`, `is_template` | 可导出/复用的 Agent 蓝图，含零干涉运行时偏好 |
| `AgentInstance` | `id`, `definition_id`, `device_id`, `worktree_path`, `pid`, `pty_id`, `phase`, `last_heartbeat_ms` | **运行时物理实例**（明确运行在某台 `Device` 上） |
| `AgentRuntime` | `id`, `kind`, `version`, `capabilities_json`, `os_support`, `binary_path` | 宿主环境探测与适配器注册表 |
| `Session` | `id`, `user_id`, `project_id`, `instance_id`, `parent_session_id`, `source_kind`, `phase`, `unknown_reason`, `verified`, `archived_at` | 完整保留 `magpie-contracts` 诚实字段与归属 |
| `Message` | `id`, `session_id`, `seq`, `role (user|assistant|system|tool)`, `content_digest`, `redacted_preview`, `tokens_json`, `cost_usd`, `cost_quality` | 元数据与不可变历史快照成本入库，遵循零假账红线 |
| `Task` | `id`, `workflow_id`, `parent_task_id`, `title`, `spec_md`, `status (pending|ready|dispatched|blocked|completed|failed)`, `acceptance_json` | 工作单元（与进程/会话生命周期解耦） |
| `TaskDependency` | `task_id`, `depends_on_task_id`, `kind (completion|artifact)` | 构成强约束 DAG，写入时检验防环 |
| `AgentAssignment` | `id`, `task_id`, `instance_id`, `worktree_id`, `dispatch_state`, `attempt_no`, `started_at`, `ended_at` | 对应一次具体 `Dispatch`，`worker_done` 需校验 `attempt_no` |
| `AgentCommunication` | `id`, `workflow_id`, `from_instance_id`, `to_target`, `kind (dispatch|worker_done|question|handoff|broadcast)`, `body`, `delivered_at`, `acked_at` | 驱动 HUD `FlightLayer` 纸飞机与协作收件箱 |
| `ToolCall` | `id`, `session_id`, `seq`, `tool_name`, `redacted_summary`, `status`, `duration_ms`, `started_at` | 供桌宠口语转译与审计详情 |
| `Workflow` | `id`, `project_id`, `objective`, `mode (manager_worker|planner_exec|pipeline|...)`, `coordinator_instance_id`, `status` | 对应一次有目标的多 Agent `Run` |
| `Bot` | `id`, `name`, `soul_md_path`, `memory_md_path`, `default_project_id`, `default_agent_def_id`, `policy_json` | 智能实体配置与独立工作目录 |
| `BotChannel` | `id`, `bot_id`, `provider (wecom|wechat_kf|qq|bilibili|slack|github|webhook)`, `secret_ref`, `binding_state`, `policy_json` | 密文引用 OS 钥匙串/DPAPI，绝不存明文密钥 |
| `Notification` | `id`, `event_id`, `severity`, `title`, `body`, `channel_targets`, `read_at`, `dedup_key` | 统一驱动桌面/手机/手环通知消除 |
| `Artifact` | `id`, `project_id`, `session_id`, `task_id`, `kind (diff|report|file|receipt)`, `sha256`, `byte_size`, `local_path` | 内容寻址存储，仅元数据全局同步 |
| `Skill` | `id`, `name`, `source`, `version`, `installed_targets_json`, `scope (global|project)` | 支持版本随行 Discovery Stub 跨 CLI 同步 |
| `MCPServer` | `id`, `name`, `transport (stdio|http_bridge)`, `endpoint_or_cmd`, `secret_ref`, `scope`, `synced_clients_json` | HTTP Bridge 隔离 Token 不注入 Agent 环境 |
| `Memory` | `id`, `scope_type (project|bot|user)`, `scope_id`, `file_path`, `git_commit_oid`, `updated_at` | 人类可读 Markdown + Git 自动提交历史 |
| `Event` | `seq`, `event_id`, `type`, `host_id`, `idempotency_key`, `payload_json`, `occurred_at_ms` | 统一事件总线底层持久表 |
| `Approval` | `id`, `session_id`, `task_id`, `fence_token`, `risk_rank (0..3)`, `summary`, `diff_preview`, `state`, `decided_by_device`, `decided_at` | 单调 `fenceToken` + `409`/`403` 安全闸门 |
| `AuditLog` | `id`, `ts_ms`, `actor`, `device_id`, `action`, `target`, `risk_rank`, `outcome`, `reason` | 不可篡改安全审计流水，按大小轮转 |

### 5.2 六组关键概念严格辨析
1. **`AgentDefinition` vs `AgentInstance`**：前者是静态能力配方（角色、Runtime 类型、允许工具），可同时衍生多个后者；后者是在具体一台 `Device` 上拥有独立工作目录与 PID 的活进程。
2. **`Session` vs `Task`**：`Session` 是一场持续交互与上下文容器（人机对话或终端），一个长 `Session` 可先后承担多个 `Task`；一个失败的 `Task` 也可换绑到全新 `AgentInstance` 的新 `Session` 上继续重试。
3. **`Project` vs `Workspace`**：`Project` 是业务归属与知识/规则/预算边界（可含多仓）；`Workspace`（Git Worktree 或文件夹副本）是执行节点在磁盘上划分出的**物理并发隔离目录**。
4. **`Bot` vs `Agent`**：`Bot` 面向外部渠道与长期记忆/日程值守（像团队项目助理/SRE 值班员）；`Agent` 面向项目代码/研究等具体任务执行。Bot 接到渠道需求后可向 `Agent` 派发 `Workflow/Task`。
5. **本地运行实例 vs 远端运行实例**：由 `AgentInstance.device_id` 决定物理算力归属。远端实例禁止伪造为本机进程控制（如本地杀进程），所有操作经 E2EE Mesh 路由到目标 `Device` 的 `AgentSupervisor` 执行后回传收据。
6. **数据存储 vs 数据同步**：本地 `SQLite + Workspace 文件` 是第一真相源（Source of Truth）；跨端同步层只按策略传递状态快照、增量事件与按需拉取的 Artifact，绝不盲目全量复制整仓代码或大体积日志到手机。

---

## 6. 本地优先（Local-First）与多设备协同架构

### 6.1 数据分级与传输策略
| 数据类别 | 必须本地保留 | 同步至配对 PC/手机 | 同步机制与约束 |
| :--- | :---: | :---: | :--- |
| **源码仓库 / Worktree / `.env`** | ✔（仅归属 `Execution Host`） | ✘（禁止整仓推手机） | 手机/远端只通过 `Diff` / 按需单文件切片接口安全查看 |
| **凭据密钥 / API Key / IM Secret** | ✔（OS Keychain/DPAPI/DACL） | ✘（永不离开归属宿主） | 跨设备只传配对公钥指纹与临时委托能力授权 |
| **项目、Task DAG、审批状态、配额、用量** | ✔（SQLite） | ✔（实时增量 + 快照） | E2EE WSS `epoch + seq` 流，手机重启后经 `Outbox`/快照立即恢复 |
| **PTY 终端流 & 工具日志** | ✔（2 MiB 环形缓冲 + 归档文件） | 按需订阅游标流 | 断线重连基于字节偏移 `cursor` 续传，手机切后台自动退订省流省电 |
| **大体积 Artifact（截图/补丁包/PetPack）** | ✔（Blob Store SHA-256） | 仅同步元数据；按需分块拉取 | 仅在用户点击查看时请求内容寻址分块下载并本地缓存 |

### 6.2 离线、断线恢复、冲突控制与远程执行流
```mermaid
sequenceDiagram
    participant Phone as "Mobile Client (展示与控制端)"
    participant Outbox as "Mobile 离线动作队列"
    participant Relay as "P2P Mesh / Tailscale / Relay (E2EE v2)"
    participant HostPC as "Home PC (Execution Host)"

    Note over Phone,HostPC: "1. 正常远控执行 (严格区分执行位置)"
    Phone->>Relay: "send(session_id, prompt) / spawn_task(host_id=HomePC)"
    Relay->>HostPC: "校验 Ed25519 设备证明 & epoch"
    HostPC->>HostPC: "在 HomePC 本地 Worktree 拉起 AgentInstance"
    HostPC-->>Relay: "推送事件流 (epoch=4, seq=102..105)"
    Relay-->>Phone: "实时更新进度与 PTY 游标"

    Note over Phone,HostPC: "2. 断网与并发冲突仲裁 (fenceToken)"
    HostPC--xPhone: "网络断开 (切换 5G / Tailscale 重连)"
    Phone->>Outbox: "离线记录用户草稿与待发拒绝指令 (carry fenceToken=19)"
    HostPC->>HostPC: "另一端 Desktop 先批准了该审批 -> fenceToken 递增至 20"
    Phone->>Relay: "重连成功: 携带 last_epoch=4, last_seq=105 握手"
    Relay-->>Phone: "补发 seq 106..120 增量事件 + 消除该审批卡片"
    Outbox->>HostPC: "冲刷离线决策 fenceToken=19"
    HostPC-->>Phone: "返回 409 FENCE_CONFLICT (已由 Desktop 处置), 安全丢弃脏重试"
```

- **MVP 最小可用同步方案（拒绝过度分布式）**：
  - 采用 **“Execution Host 为权威主副本（Single Authority per Instance/Run）” + “手机/副机状态订阅 + 离线动作 Outbox 队列”**。
  - **禁止多主双向同时改同一 Task/Run**：布局与 Run/Task 变更一律在所属 Execution Host 的 SQLite `IMMEDIATE` 事务内定序生成单调 `seq` 与 `fenceToken`，其余端以客户端乐观更新 + Host 权威回执为准；彻底消除复杂 CRDT 工程负担与分裂脑风险。

---

## 7. 安全、权限边界与沙箱机制

1. **双零干涉与零明文密钥暴露**：
   - 借鉴 `orca` `HttpBridge`，远端 HTTP MCP 的 OAuth/Header 密钥留在 `magpie-core` 加密库内，只向 Agent CLI 暴露无密钥本地 `stdio-bridge`；
   - IM 渠道 Secret、Tailscale/Mesh 私钥在 Windows 使用 **DPAPI + Win32 SDDL DACL**，macOS 使用 Keychain，Linux 使用 Secret Service / 仅限所有者 `0600` 文件。
2. **Loopback 越权防护**：
   - 保持严格 `Host` / `Origin` / Bearer Token 校验；Desktop-Tauri `tauri.conf.json` **立即废除 `"csp": null`**，启用明确白名单 CSP；
   - 增加基于 OS 内核级本机 Socket 对端 PID/SID 校验机制思路，防止同机恶意脚本猜端口（即使泄露也无从跳过 Bearer）。
3. **跨渠道审批铁律与风险分级升级**：
   - 命令行风险分析器从 `risk.rs` 朴素子串匹配升级为 **基于 shell 分词器（解析管道 `|`、重定向 `>`、命令拼接 `&&`/`;`、`sudo`/`rm`/`git push --force`/`curl|sh`）的 AST/词法静态审查**；
   - `rk >= 2` 在手环和 IM 渠道物理返回 `403 HIGH_RISK_CIRCUIT_BREAKER`（仅允许 `deny`），高危批准只能在受生物识别/本机桌面确认的 `SecuritySurface` 完成；
   - Bot 外部来信严格做数据围栏（明确标注来源身份与不可信标记），群聊与直播弹幕 100% 禁止写入任务或审批状态。
4. **4 级最小权限插件沙箱**：
   - `data`（纯皮肤/`PetPack` 资源校验魔数，防路径穿越）；`declarative`（纯 JSON 规则/UI 树）；`sandboxed-ui`（不透明源 `sandbox="allow-scripts"` + `connect-src 'none'` iframe）；`external-rpc`（剥离 `HOME`/`USERPROFILE`/`MAGPIE_DECK_HOME` 环境变量，Windows 绑定 Job Object 限制子进程内存与退出回收，按 Manifest 白名单拦截网络与 API 调用并全量写入 `AuditLog`）。
