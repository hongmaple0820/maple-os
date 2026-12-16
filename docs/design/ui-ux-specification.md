# MapleOS UI/UX 全面重新设计规范

> **设计基准**：结合 `magpie-hud` 的 Obsidian / Ceramic 玻璃通透质感与 `orca` 的安静克制 Monochrome 工作站规范（`STYLEGUIDE.md`），彻底根治实机截图暴露的 Win32 白条遮挡、388 条平铺过载与桌宠克隆死板问题。  
> **作者**：鸿枫 (hongmaple)

---

## 1. 现状 12 维交互与视觉审视诊断

对照用户提供的 Windows 11 实机截图（`media_1796874972295_0416fbb4.jpg`）与代码现状，逐一回答设计层面的核心拷问：

1. **主界面是否清晰？** ✘ 8 个后台管理 Tab 并列，真正核心的项目/多 Agent 协同被淹没在设置、小票、衣橱与网格之间；顶部/底部被破损白条窗口拦腰斩断。
2. **导航是否合理？** ✘ 缺乏 `Project -> Workspace -> Session` 纵深主线；左下角节点区未设文本截断在 `224px` 栏内挤压错位。
3. **Agent 是否容易发现与管理？** ✘ 用户无法直观区分「静态模板」与「运行中实例」，点击启动 CLI 后找不到实时输出流和生命周期控制。
4. **多 Agent 并行执行是否直观？** ✘ 缺少并发工作台与拓扑流，用户不知哪几个 Worktree 在并行工作、谁阻塞在谁身上。
5. **会话与项目关系是否清晰？** ✘ 会话页面把 388 个混合着各历史项目的条状卡片平铺在单列表里，无项目折叠、无搜素。
6. **用户是否能快速理解 Agent 正在做什么？** ✘ 仅展示笼统的 `running/unknown` 标签，缺少流式工具语义转译与当前所在文件/步骤摘要。
7. **运行失败是否容易发现和处理？** ✘ 崩溃/拒绝/阻塞无统一异常告警收容与一键重试引导，Tauri 启动失败甚至曾无声闪退。
8. **HUD 是否具备真正使用价值？** ✘ 目前只打印毫无行动价值的 `0/388 Agents Deck`，展开仅支持粗糙 `[OK]/[No]` 两个审批按钮，不能回答多选题、看 Diff 或跳转原终端。
9. **桌宠是否与工作流融为一体？** ✘ 6 只长相雷同的暗色静态企鹅状贴图与重复「羽伴」标签纯占屏幕空间，物理和社交循环根本未运行。
10. **Bot 是否具备统一管理入口？** ✘ 仅是填写企微/QQ/B 站 Token 的参数表单，看不见 Bot 的身份人格、记忆文档与已触发任务。
11. **多设备切换是否自然？** ✘ 停留在冷冰冰的配对表，缺少“执行主机胶囊 + 远程显示态”清晰标识，手机未持久化。
12. **多任务并发时是否信息过载？** ✘ 当前未做“活跃态过滤 + 沉睡折叠 + 胶囊收容”，一旦开 5 个 Agent 立即全屏告警轰炸。

---

## 2. 视觉设计系统规范（Quiet Workstation + Lucid Ambient）

### 2.1 色彩与材质分层（融合 `orca` + `magpie-hud`）
- **Obsidian（默认暗岩工作站）**：工作台画布 `#0f1014` (`--bg`)、卡片面 `#17191e` (`--card`)、悬浮浮层 `#1e2128` (`--popover`)、1px 极细分割线 `rgba(255,255,255,0.08)` (`--line`)、文本主色 `#eceff4`。
- **Ceramic（日光釉白模式）**：画布 `#f4f5f8`、卡片 `#ffffff`、1px 分割线 `rgba(15,23,42,0.08)`，严格保证两套主题下文字与图形对比度 >= 4.5:1。
- **克制用色原则**：中性灰承载 90% 的骨架 Chrome（代码编辑器与终端已是彩色主角），彩色严格留给真实语义态：
  - 运行绿 `#34d399`（Working）、待批琥珀 `#f59e0b`（Waiting / Decision Gate）、高危珊瑚 `#f87171`（Error / High-Risk `rk>=2`）、主行动蓝 `#3b82f6`（每组动作最多 1 个主 CTA）。
- **字体与数字对齐**：Sans 优先 `Geist / Inter / Microsoft YaHei UI`，代码与路径强制 `--font-mono`，所有计数、百分比、金额、时间戳强制 `font-variant-numeric: tabular-nums`。
- **三层海拔与安全隔离面 (`SecuritySurface`)**：
  1. Level 1（1px Hairline 边框，用于工作区列表与分割面板）；
  2. Level 2（轻微外框+`shadow-xs`，用于工具按钮与状态徽章）；
  3. Level 3（`shadow-floating`，仅用于命令面板、浮出菜单与 Toast）。**所有涉及信任、权限放行、高危指令、证书确认的对话框与卡片强制使用不可被插件主题覆盖样式的 `SecuritySurface`**。

### 2.2 交互反馈与防夸大文案规范（借鉴 `orca` UX 准则）
- **反馈时长分级**：`0–100ms` 无等待动画；`100ms–1s` 仅禁用按钮防连点；`1s–3s` 禁用 + 微型旋转器（预留固定宽度防按钮抖动）；`>3s` 展示明确阶段文案与取消入口。
- **绝不夸大状态文案**：未收到目标通道的真实回执前显示「正在投递至 Codex 队列…」，严禁直接写「已成功执行」；无真实额度/价格数据永远显示 `—`，绝不显示 `0%` 或 `$0.00`。
- **安静的退出路径**：`取消 / 关闭 / 放弃` 统一使用无底色 Ghost 按钮且不绑高危红或快捷键角标。

---

## 3. 完整页面清单与导航架构

```mermaid
flowchart LR
    RAIL["自适应 AppRail (7大核心入口 + 底部工具簇)"] --> DASH["1. Control Room (Dashboard)"]
    RAIL --> PROJ["2. Projects 列表 -> 5. Project Workspace"]
    RAIL --> SESS["3. Sessions 检索 -> 4. Session Workspace (Chat <-> PTY)"]
    RAIL --> AGENTS["4. Agents & Collab -> 2. Agent Center / 6. Control Room DAG / 7. Task Center"]
    RAIL --> BOTS["5. Bot Center (花名册 / 频道 / 自动化)"]
    RAIL --> EXT["6. Skills / MCP / Plugin 集成中心"]
    RAIL --> DEV["7. Device Center (多PC Mesh / 手机 / 穿戴)"]
    RAIL --> UTIL["底部工具簇: 12. Notification Center / 用量账本 / 设置 (HUD & Pet)"]

    DASH -->|"点击某Agent实例"| ADETAIL["3. Agent Detail"]
    DASH -->|"打开HUD控制"| HUDSET["9. HUD Settings"]
    DASH -->|"打开桌宠设置"| PETSET["10. Desktop Pet Settings"]
    HUD["桌面 HUD 4态悬浮窗"] -->|"一键聚焦 / 跳转"| SESS
    PET["桌面多宠协同舞台"] -->|"点击审批/气泡"| ADETAIL
```

---

## 4. 全部 13 个核心页面布局、组件与交互详设

### 4.1 Dashboard（Control Room 总览控制室）
- **布局**：顶部单行环境胶囊（本机/远端 Host 切换 + 全局搜寻 `Ctrl+K`） → 黄金两栏（左 65%：活跃 Run/DAG 卡片流 + 待人工决策卡片；右 35%：活跃 `AgentInstance` 心跳榜 + 今日真实开销 & 配额预警条 + 快捷 3D 热敏小票入口）。
- **克制红线**：当 0 个任务跑动时，展示极简“启动新项目任务 / 一键连接本机 CLI / 查看近期交接小票”三选一引导卡，**绝不拿 388 条僵尸历史塞满首页**。

### 4.2 Agent Center（Agent 定义与实例中心）
- **顶部双段切换**：`运行实例 (Live Instances)` | `能力模板 (Agent Definitions)`。
- **实例池**：按所属 Host 与 Project 分组，显示实例名称、角色徽章、当前工作目录/Worktree、CPU/内存占位、绑定 Session、真实阶段标签，支持一键 **暂停 / 恢复 / 重启 / 终止 / 打开日志**。
- **模板库**：卡片展示角色定位、首选 Runtime、默认允许 MCP/Skills，一键从模板启动实例或克隆模板。

### 4.3 Agent Detail（单 Agent 深度详情页）
- **三栏紧凑设计**：头部（身份、Runtime 能力矩阵徽章、所属 Project、操作栏）+ 左侧运行日志与时间线（含 Subagent 甘特子条）+ 右侧配置抽屉（透传模型/思考强度偏好、允许工具范围、关联的桌宠分身形象与声音设置）。

### 4.4 Session Workspace（统一会话工作区）
- **左栏（260px 可折叠）**：顶部搜索框（保留 DOM 引用防止刷新打断输入）+ 默认折叠的分组树：`● 活跃与待批` → `◐ 今日最近` → `○ 历史归档 (AI Vault)`，**彻底解决 388 条平铺卡顿**。
- **主工作区（支持 1~4 分屏）**：顶部栏展示归属（`Project / Worktree`、`Agent`、`source.kind` 诚实标签）、`Structured Chat | Native PTY | Diff` 一键切换开关、一键跳转原 IDE 窗口按钮、隐藏 Git Ref 检查点回滚下拉；底部统一输入框（支持文件/截图上下文附带与快捷键提示）。

### 4.5 Project Workspace（项目工作台）
- **顶部项目导航条**：项目名称 + 仓库类型（Git / 文件夹 / 多仓组）+ 活跃 Worktree 数 + 预算使用条。
- **子视图选项卡**：`Worktrees 并发舱`（每个分支的工作状态、超前/落后提交数、一键合并/清理）| `文件与 Diff 审阅` | `Knowledge & Memory`（直接编辑并 Git 版本化保存 `AGENTS.md` / 项目记忆）| `规则与工具绑定`（项目级 MCP/Skills 白名单）| `Artifacts 交付箱`。

### 4.6 Multi-Agent Control Room（多 Agent 编排控制室）
- **核心视觉区（解决 Orca 仅有 CLI 的痛点）**：
  - 上半部：**交互式 Task DAG 拓扑画布**（节点显示任务标题、依赖连线、状态色、当前分配的 `AgentInstance` 头像与耗时）；
  - 下半部：**Coordinator Mailbox & Decision Gate 实况流**（左侧看 `@all`/`@coder` 间真实通信与 `worker_done` 交付包；右侧置顶需要人类裁决的 `DecisionGate` 与被挂起的高危审批）。
- 支持一键启动 6 种协作模板、暂停整条 Run、对 `failed` 节点点按 `Retry / Reassign`。

### 4.7 Task Center（全局任务队列中心）
- **跨项目全局待办与任务追踪**：统一视图按 `Blocked (需我决策)` / `Dispatched (执行中)` / `Ready (排队中)` / `Completed / Failed` 过滤，支持直接从 GitHub Issue / Linear / Bot 来信一键转为结构化 `Task`。

### 4.8 Bot Center（智能 Bot 中心）
- **三列结构**：左列 Bot 花名册（含形象、在线渠道图标、最近自省时间）；中列 **灵魂与记忆工坊**（分屏直接查看/回滚 `SOUL.md` 与 Git 提交版的 `MEMORY.md`，手动触发一次「只读巡检 Look-around」或查看夜间记忆整理 Diff）；右列 **渠道绑定与自动化 Automations**（配置企业微信/QQ/Slack/GitHub/B 站/Webhook 开关、触发器 Cron 与 `--precheck` 测试结果）。

### 4.9 HUD Settings（HUD 与桌面悬浮设置）
- **所见即所得预览盒 + 分组设置卡**：实时切换 4 种形态（`bar` / `notch` / `dock` / `orb`）、启用与否「仅显示活跃 Agent」、`opacity` 滑块、流光风格/动效、多显示器选择与 Notch 中心安全宽、全局不抢焦审批热键组合、OBS/隐私脱敏与防录屏开关键。

### 4.10 Desktop Pet Settings（桌宠编队与资产设置）
- **编队与角色映射表**：展示主宠「小鹊」及每个 Agent 分身的绑定规则（绝不出现无主重复「羽伴」）、支持调整大小/互动唤醒灵敏度（鼠标/全屏游戏退让开关）、`PetPack v1`（透明 `.webm`/`.mov`）导入校验器、以及 1 键开关「仅在有活跃任务时现身」节能策略。

### 4.11 Device Center（多设备、Mesh 与穿戴中心）
- **主机卡片流**：清楚区分 **Execution Host**（本地 PC、家/公司 Tailscale 节点、SSH 服务器）与 **Control Client**（手机 App、Web 浏览器），显示每台机器的 TLS 指纹、离线积压队列深度、延迟、快速生成配对二维码；下方专设 **穿戴设备与安全闸**，预览手环 `<512B` 帧样式、测试 4 种摩斯震动并确认高危（`rk >= 2`）物理熔断锁定状态。

### 4.12 Notification Center（消息与通知收件箱）
- 按严重程度（`High-Risk Blocked` > `Task Failed` > `Worker Done` > `Quota Alert` > `Bot Digest`）汇总去重通知，一键跳转到目标 `Session`/`Approval`/`Task`，支持全局免打扰时段（DND）与 5 音色提醒试听。

### 4.13 Skills / MCP / Integration Center（能力与集成中心）
- **Skills 页**：展示已安装技能及跨 CLI（`.agents/skills`、Claude、Codex、OpenCode 等）版本一致状态，一键安装或更新；
- **MCP 页**：集中管理 11 家 CLI 客户端的 MCP 服务器配置（可视化展示「Zero-Secret HTTP Bridge 托管中」盾牌徽章，确认密钥不落入目标 CLI 配置）；
- **Plugins 页**：以 4 级权限模型列出内置模块与外部插件，清晰展示每个外部插件被授予的能力标签、真实内存占用、`AuditLog` 最近调用，以及沙箱 UI 预览槽。

---

## 5. HUD 与 Desktop Pet 专项交互及 Win32 彻底修复规范

### 5.1 HUD（桌面哨兵）交互规范
- **窗口物理形态彻底修复**：严格执行 `magpie-hud` 验证的 5 层 Win32 无边框栈（创建时 `.with_no_redirection_bitmap(true)` + `.with_undecorated_shadow(false)` -> 擦除 `WS_CAPTION/WS_EX_APPWINDOW` + `DWMWA_WINDOW_CORNER_PREFERENCE=DONOTROUND` + `DWMWA_BORDER_COLOR=NONE` -> 绕开 `tao` 异步重写改用同步 `ShowWindow(SW_SHOWNOACTIVATE)` -> 每 tick O(1) `ensure()` -> 首帧双 `rAF` 就绪再展示），**确保 0px 白条、0px 异色边线、零抢焦**。
- **默认收起态极简信息密度**：仅展示 **活跃中 (`working`/`waiting`/3 分钟内 `done`)** 引擎芯片 + 边沿 `DockEnds(head 待批数 / tail 新通知数)` + 右侧紧凑额度和重置轮播槽；当 0 个任务活跃时缩成极小呼吸态胶囊（绝不再显示 `0/388`）。
- **真纸飞机联动**：仅在收到真实 `agent.communication`（`dispatch`/`handoff`/`question`）事件时在目标芯片间起飞，如发送被拒则半途落地弹错。

### 5.2 Desktop Pet（伴随交互层）交互规范
- **统一单窗底带（或每屏单一透明渲染带）**：彻底取消强遮挡 CockPit 的 `alwaysOnTop` 死板矩形条；在正常高度与空白区实施 Host 15ms 游标轮询穿透租约（非透明芯片与气泡外 100% 鼠标穿透，按下 `Ctrl` 右键临时锁停）；检测到全屏游戏/会议或用户静置 90s 自动休眠停帧（`0 fps`）。
- **分身识别度革命**：重绘主宠「小鹊」及前 6 位高频 Agent（Claude/Codex/DSH/Antigravity/OpenCode/Gemini）的 **差异化高辨识矢量轮廓、配饰（护目镜/画笔/天线/怀表）与专属色盘**；非预设客户端直接取注册名首词（如 `Cursor`、`Cline`），永不出现重复「羽伴」。
- **1D 排斥与有语义协作**：恢复服务端 `tick_physics` 与前端缓动同步，气泡自动计算 1D 排斥防互相遮挡；点击待批气泡直接展开内联 `SecuritySurface` 裁决卡（含高危拦截说明）。

---

## 6. 核心操作流程与标准化状态反馈矩阵

### 6.1 两条核心黄金操作路径
1. **路径 A（3 步发起跨 Agent 协同开发）**：在 `Projects` 选定项目 -> 进 `Control Room` 选 `Planner/Executor` 预设并输入目标（例如“重构并发测试并出审阅报告”）-> 在拓扑图看 Planner 产出 DAG 经一键批准后，自动在独立 Worktree 并行派发 Codex + Claude 执行并收票汇总。
2. **路径 B（零打断桌面与移动协同审批）**：桌面编码中右上方 HUD 变为琥珀脉冲且小鹊举牌「Codex 请求执行数据库迁移 (`rk=2`)」-> 手环震动但“批准”锁灰仅显示“拒绝” -> 用户在电脑按 `Ctrl+Alt+Shift+1`（不切出 IDE）或打开手机 FaceID 指纹查看 Diff 确认放行 -> 全端 `fenceToken` 瞬间同步消卡，Agent 继续。

### 6.2 标准化 UI 四态设计矩阵
| 状态类别 | 明确展示原则 | 用户可执行操作 |
| :--- | :--- | :--- |
| **Empty（空状态）** | 坦诚说明原因（如「当前无运行中 Agent」「未配置任何渠道 Bot」），绝不造假数据填充 | 给出明确的 1–2 个动作 CTA（如「打开模板库创建」「安装本机 Hook」「扫一扫已有项目」） |
| **Loading（加载状态）** | 仅在 >200ms 时局部呈现骨架屏，保留既有已渲染内容与搜索框焦点，绝不整屏白板 | 支持中断或后台切换界面 |
| **Error（错误状态）** | 暴露真实错误码与来源（如 `409 FENCE_CONFLICT`、`SESSDATA 过期 (-101)`、`daemon 未就绪`） | 一键复制诊断、重试或直接跳转凭证/连接设置页 |
| **Recovery（中断/离线恢复）** | 顶部克制横幅提示「与家庭台式机已断开 · 2 条草稿与操作已在本地排队」 | 一键「手动重连」「查看离线队列」「丢弃过期操作」 |
