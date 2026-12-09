# 鹊枢（Magpie Deck）v2.1 生产级产品与技术架构总方案

> [!IMPORTANT]
> **文档效力声明**：本文档为 **v2.1 定稿方案（已完成架构评审修订，待开工）**，全面取代早期的 [v1.0 蓝图](file:///e:/project/maple/magpie-plugin-pack/docs/magpie-deck-blueprint.md)。本方案先对 `E:\project\maple\magpie-deck` 现有 v0.1 原型的结构性缺陷进行逐条源码级复盘，随后完整落盘经 `/grill-me` 逐项拍板锁定的 **7 项核心架构决策**、**6 大参考项目吸收与洁净室合规矩阵**、**6 大角色全景设计**，以及**分阶段垂直闭环达到可正式发布（GA）标准的工程路线图**。
>
> **v2.1 架构评审关键修订摘要**：① 明确 `magpie-deckd` 纯 Rust 内核为长期唯一真源，重写 `magpie-hud` 桥接为本地端口 `3477` 鉴权反代模式（严格兼容 `connect-src 'none'` 与 `#focus=` 槽）；② 将 Phase 1 拆分为 `v1.0-RC`（5 大主力客户端闭环 + Win 安装包 + 107 份 `corpus/` 黄金回归）与 `v1.0-GA`（全量 27 扫描器 + 情报雷达 + 跨平台 CI）；③ 诚实拆解 iOS 锁屏保活约束（零云端仅保 Android，或走零正文加密唤醒推送），并将手环 Tier-1 细分为 Tier-1A/1B（4 种摩斯震动划归 Tier-2 原生腕端）；④ 将 `Alt+1..9` 替换为低冲突热键 `Ctrl+Alt+Shift+1..9` / 两段式 `Alt+Shift+M`，全屏透明窗改为「顶部紧凑 HUD + 底部紧凑桌宠舞台带」并校准 WebView2 内存预算；⑤ 确立 Pinned 自签 TLS（TOFU）为 Mesh 默认主轨、明晰代码签名/企微公网入口/B站实验性风险；⑥ 在 `/swarm` 并行开发前设立 **Wave 0 串行前置门禁**（归档 v0.1、保留合规资产、同步跨仓规则、冻结契约）。

| 元数据项 | 规范定稿值 |
| :--- | :--- |
| **文档状态** | **v2.1 定稿方案（已完成架构评审修订，待开工）** |
| **产品定位** | 跨端多 Agent 实时指挥甲板、桌面灵动 HUD、多桌宠协作舞台与 IM/穿戴控制中枢 |
| **核心演进原则** | **单核双栖、零割裂、零假闭环、双零干涉（绝不触碰 Agent 配置与模型供应商）** |
| **PC 正式技术栈** | **纯 Rust 模块化微内核（Cargo Workspace）+ Tauri 2 单体原生安装包 + Vite/React/TS 前端** |
| **移动与穿戴栈** | **Flutter 原生跨端（Android / iOS）+ Kotlin / Swift 原生后台保活与双层手环通道** |
| **外部扩展体系** | **声明式资产包（`PetPack v1` / 主题 / 规则）+ 进程外 JSON-RPC/MCP 协议插件 + 沙箱 UI 槽** |
| **作者与官网** | **鸿枫 / hongmaple** · https://scale-os.hongmaple.top/ |
| **许可与规范基线** | `maple-strike` 8 项开源规范（Community License v1.0：PolyForm Noncommercial 1.0.0 + Part II） |

---

## 核心决策定稿总表（`/grill-me` 逐项拍板结果）

| 决策编号 | 决策主题 | 最终锁定方案 | 核心收益与止损点 |
| :--- | :--- | :--- | :--- |
| **决策 1** | **与 `magpie-hud` 的关系与底座止损** | 推倒重构 `E:\project\maple\magpie-deck` 的空壳实现；1:1 继承并移植 [plugins/magpie-hud](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/index.mjs) 经过实战检验的真核语义与 Obsidian/Ceramic 设计语言，建立**单核双栖、零割裂**关系 | 彻底消除“独立版反而不如插件版”以及 `magpie-deck` 启动后搞残 `magpie-hud` 面板的灾难 |
| **决策 2** | **PC 安装包形态与运行时** | **纯 Rust 核心（Cargo 多 Crate）+ Tauri 2 单体原生安装包**（Win NSIS `Setup.exe`/`.msi` + 可选便携包、macOS `.dmg`、Linux `.AppImage`/`.deb`，内置 `tauri-plugin-updater`、`tauri-plugin-autostart`、原生态卸载） | 体积约 10–15 MB，零 Node.js 环境依赖、零黑框 `.cmd`、系统“应用与功能”正规安装卸载与自动更新 |
| **决策 3** | **软件内部与外部插件化机制** | **内置功能模块化 Rust Crate**（统一 `PluginRegistry` Trait，可开关/懒加载/计量）；**外部扩展采用分层双轨**：声明式资产包 + **进程外 JSON-RPC/MCP 协议插件**（支持 JS/Python/Go/Rust）+ 沙箱 iframe UI 槽 + 本机 HTTP 桌宠控制 API | 既保证纯 Rust 主程序轻量安全，又让外部开发者无需编译 Rust/WASM 即可开发 IM/Agent/桌宠扩展 |
| **决策 4** | **移动端与手环技术栈** | **Flutter 原生跨端（Android / iOS）+ Kotlin/Swift 原生通道**（Android 前台保活服务 + Tier-1 全厂商富通知 `MessagingStyle`/`RemoteInput` + Tier-2 小米 Vela / 华为 Wear Engine / Apple Watch 真机原生插件） | 告别假 `.jsx` 对象壳与桌面网页硬塞 WebView；实现真后台保活、高质感移动端 UI 与全厂商手环抬腕处置 |
| **决策 5** | **PC 前端与多桌宠美术管线** | PC 前端采用 **Vite + React + TypeScript** 继承升华 `magpie-hud` 的 Obsidian/Ceramic 视觉；多桌宠采用**双轨渲染**：主包内置高精分层矢量骨骼/Lottie 多宠编队（保持 ~10–15 MB）+ 原生支持导入 `PetPack v1` 透明视频（`VP9-Alpha .webm` / `HEVC .mov`） | 在保持极轻安装包的同时实现极高颜值与可玩性，完美兼容 `dsh-pet` 风格的 AI 视频生成管线 |
| **决策 6** | **微信 / QQ / B站 IM Bot 策略** | **官方合规主轨 + 开源桥接兼容**：微信默认走企微自建应用/微信客服（+可选隔离个人号桥）；QQ 兼容 OneBot v11 WS（NapCat/Lagrange）+ 官方 Bot；B站支持主号私信控制 + 直播弹幕脱敏桌宠剧场（物理禁用弹幕审批） | 兼具企业级合规零封号与极客社区高频玩法，群聊与直播弹幕从架构层切断指令注入 |
| **决策 7** | **交付节奏与质量闸门** | 先完成 **v2.1 评审定稿**；正式开工后先过 **Wave 0 契约冻结与底座止损门禁**，再按 **垂直闭环路线图（v1.0-RC → v1.0-GA → v1.2 → v1.4 → v1.6）** 推进，每一版均须达到零假桩、真闭环、可上正式环境的标准 | 杜绝“一下午全线铺开 = 全线空壳”或 Phase 1 过载翻车，确保每个里程碑交付即可日常主力使用 |

---

## 第 1 章：v0.1 翻车根因复盘与「零假闭环」红线

在设计新架构前，必须以最诚实的工程视角，记录当前 `E:\project\maple\magpie-deck` 为什么是一个“不能用、体验差、且会反噬现有 `magpie-hud` 插件”的失败原型。以下结论全部经过源码逐行核验：

### 1.1 逐模块源码级实证诊断

1. **桌面启动跑假数据，真实守护进程完全是空转壳**
   - [start-desktop.cmd](file:///E:/project/maple/magpie-deck/start-desktop.cmd#L16) 弹出控制台黑窗后，启动的竟然是测试演示脚本 [scripts/dev-demo.mjs](file:///E:/project/maple/magpie-deck/scripts/dev-demo.mjs#L88-L182)，硬编码写入 3 个假额度和 5 个假会话（`demo-claude`、`demo-codex`、`demo-antigravity`、`demo-opencode`、`demo-aider-mtime`）。
   - 而真正的守护进程入口 [apps/daemon/src/server.mjs](file:///E:/project/maple/magpie-deck/apps/daemon/src/server.mjs#L1-L36) **压根没有导入** `@magpie-deck/plugin-agent-scanners` 与 `@magpie-deck/plugin-intel-radar`；[plugins/builtin-agent-scanners/src/scanner.mjs](file:///E:/project/maple/magpie-deck/plugins/builtin-agent-scanners/src/scanner.mjs#L27-L150) 也只是 150 行的泛化目录扫描桩，完全不认识 Claude Code、Codex、DSH、Antigravity、OpenCode 等真实数据路径与格式。
2. **审批与发消息只是“自改本地数据库”，零真实投递**
   - 在 [apps/daemon/src/server.mjs](file:///E:/project/maple/magpie-deck/apps/daemon/src/server.mjs#L823-L845) 中，批准或拒绝只更新了本地 SQLite 表并广播 UI 事件；在 [apps/daemon/src/mcp-router.mjs](file:///E:/project/maple/magpie-deck/apps/daemon/src/mcp-router.mjs#L112-L160) 中，`send_message` 仅把消息存进本地 `mcp-messages.json`。整套系统**没有移植** `magpie-hud` 已经跑通的 `lib/delivery/`、`lib/channel.mjs`、`lib/claude-hooks.mjs` 与 `lib/launcher.mjs`，无法真正唤醒或回写任何本机 Agent。
3. **寄生破坏原本好用的 `magpie-hud` 插件**
   - [plugins/magpie-hud/index.mjs](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/index.mjs#L45-L54) 一旦探测到 `daemon.lock`，就会关闭 `magpie-hud` 自己的桌面 HUD，并将本地面板服务的引擎强制传为 `null`（`startPageService(options, null)`），导致 [lib/pageservice.mjs](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/lib/pageservice.mjs#L9-L13) 返回 `requires: "engine"` 报错、插件面板残废，同时把 10 个 MCP 工具转发给没有真扫描器的 `magpie-deckd`。
4. **PC 端不是安装包，安装/更新/卸载停留在开发脚本级别**
   - [apps/desktop-rust/Cargo.toml](file:///E:/project/maple/magpie-deck/apps/desktop-rust/Cargo.toml#L1-L22) 只是裸 `tao + wry` 壳，没有 Tauri 2 打包器、NSIS/MSI/DMG/AppImage、自动更新或系统卸载注册；[apps/desktop-rust/src/main.rs](file:///E:/project/maple/magpie-deck/apps/desktop-rust/src/main.rs#L675-L718) 自己不会拉起或托管守护进程。
   - [install.ps1](file:///E:/project/maple/magpie-deck/install.ps1#L51-L65) 强制要求终端用户本机预装 Node.js >= 22，采用“拷贝散装 `.mjs` 源码 + NTFS 目录联接 + `.cmd` 垫片”方式，完全不符合普通 PC 软件的安装与升级标准。
5. **PC UI 审美大倒退且充斥调试残留**
   - 对比 [magpie-hud](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/webapp/shared/tokens.css) 的 3,211 行精修 Obsidian/Ceramic CSS，`magpie-deck` 的 `apps/web-cockpit/public/*.css` 合计仅 695 行，降级为粗糙的深蓝纯文本列表；[cockpit.html](file:///E:/project/maple/magpie-deck/apps/web-cockpit/public/cockpit.html#L78-L79) 首页甚至直接放着 `+ Low Ask` / `+ Critical Ask` 测试按钮；[hud.mjs](file:///E:/project/maple/magpie-deck/apps/web-cockpit/public/hud.mjs#L122) 用系统 emoji `"🐦"` 当图标，[stage.mjs](file:///E:/project/maple/magpie-deck/apps/web-cockpit/public/stage.mjs#L97-L127) 的桌宠是 30 行简易 SVG 轮廓。
   - T3 工作台在前端 [cockpit.mjs](file:///E:/project/maple/magpie-deck/apps/web-cockpit/public/cockpit.mjs#L552-L574) 仅有一个“加载目录树”按钮（无 Diff/Checkpoints/Worktree/Terminal UI）；后端 [pty-manager.mjs](file:///E:/project/maple/magpie-deck/plugins/builtin-t3-workbench/src/pty-manager.mjs#L118) 用普通管道 `spawn` 冒充 PTY，[session-launcher.mjs](file:///E:/project/maple/magpie-deck/plugins/builtin-t3-workbench/src/session-launcher.mjs#L34-L42) 以 `stdio: "ignore"` 射后不管。
6. **多 PC Mesh 协议自相矛盾，移动端/手环/IM 全线空壳**
   - [server.mjs](file:///E:/project/maple/magpie-deck/apps/daemon/src/server.mjs#L1253) 绑定明文 `http://`，而 [mesh-node.mjs](file:///E:/project/maple/magpie-deck/packages/core/src/mesh-node.mjs#L233-L270) 强制拒绝非 `https://`/`wss://`，导致 `/api/mesh/pair` 在正常配置下根本报错，且 daemon 无对外主动连接其他 PC 的客户端。
   - [apps/mobile/package.json](file:///E:/project/maple/magpie-deck/apps/mobile/package.json#L4-L20) 声称 React Native + Nitro 却连 `react` 依赖都没有，`.jsx` 页面是 6–10 行返回纯对象的空壳；iOS 是 20 行静态文字；Android 是 WebView 套 PC 网页，未接入后台长连保活服务，`velaBridge` 与 `wearEngineBridge` 在 `MainActivity.kt` 中声明后从未被实际调用；`wear-vela`、`wear-harmony`、`wear-watchos` 均为无真实通信/无真实点击回调的静态界面；`builtin-im-bus/src/adapters/` 5 个适配器仅 19–35 行数据映射函数，零网络收发能力。

### 1.2 确立 v2.0「零假闭环 / 反纸糊样板间」六条工程铁律

> [!CAUTION]
> 以下 6 条铁律写入 v2.0 的 CI 门禁与 `@verifier` 验收红线，任何阶段违反一条即判为不可发布：
> 1. **严禁空壳模块充数**：不允许存在只返回 JSON 占位对象、空闭包 `{}`、或未接真实传输通道的页面/适配器却宣称某端“已实现”。
> 2. **严禁默认启动演示数据**：正式发布二进制绝不自动注入任何写死的假会话、假额度或假消费；空闲即诚实呈现零态引导，仅允许用户在设置里主动开关带有显著 `[沙盒演练]` 水印的体验模式。
> 3. **严禁在正式 UI 留存调试按钮**：主驾驶舱、HUD 与移动端界面绝不允许出现 `+ 触发测试审批`、`推手环测试` 等开发者造数按钮（仅保留在受控调试命令或专门的诊断抽屉内）。
> 4. **严禁破坏既有 `magpie-hud`**：独立端上线前后，Magpie 插件形态的功能、面板与视觉不得出现任何退化或断连。
> 5. **严禁未移植真扫描/真投递就做周边外围**：必须先让 PC 端真能扫到本机 Agent、真能把审批和回复回写进 Agent、真能精准前置跳转原窗口，再推进手机/手环/IM。
> 6. **严禁将脚本压缩包冒充 PC 安装包**：PC 正式版必须由正规安装包（`.exe` Setup / `.msi` / `.dmg` / `.AppImage`）交付，零外置运行时依赖、零黑框弹窗、支持正规卸载与版本自更新。

---

## 第 2 章：六大参考项目深度拆解与洁净室合规矩阵

对 `E:\project\maple\tmp\` 下全部 6 个参考项目及 `magpie-plugin-pack` 自有资产逐一完成代码与许可证核验，形成明确的「吸收—避坑—合规」决策表：

| 参考项目 | 许可证 | 经核验的核心亮点与工程精华 | 坚决规避的短板 / 陷阱 | 合规与洁净室边界 |
| :--- | :--- | :--- | :--- | :--- |
| **[magpie-hud](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/README.md)**（自有成熟资产） | Community License v1.0 | 105+ Agent 动态同步检测、27 类真扫描器、DSH/Codex/Claude 真实事件折叠与回写投递、多源额度仲裁、8,988 模型快照账簿、3D 热敏小票、Obsidian/Ceramic 设计系统与 10 个 MCP 工具 | 仅受限于宿主插件框架无法提供原生多屏透明舞台、移动端网格、手环通道及 T3 独立工作台 | **核心真源**：1:1 完整移植其算法、协议、诚实口径与视觉语言至 Rust 核心与 React UI |
| **[agent-hud-open](file:///E:/project/maple/tmp/agent-hud-open/README.md)** | Apache-2.0 | Rust 多 Crate 分层、边缘呼吸流光（绿/黄/红映射最紧张额度 + 工作态流速加速）、Simple 模式（图标嵌在额度环内，干活变小机器人）、10 分钟无人批复自动交还防卡死、纸飞机跨会话传话与 Apple Watch 语音发任务、CI 诚实检查 | 舍弃每屏独立重型 WebView（每屏 70–170 MB 内存）以及仅绑定 Apple iCloud 生态的同步限制 | 遵循 Apache-2.0 保留致谢声明，核心理念以独立 Rust/TS 代码自主实现 |
| **[t3code](file:///E:/project/maple/tmp/t3code/README.md)** | MIT | 「复用用户既有订阅登录，不卖 Token 不碰供应商配置」哲学、`Orchestrator -> EventSink -> EffectWorker` 单事务状态流、隐藏 Git Ref 检查点、每线程独立 Git Worktree、正牌多平台安装包与包管理器分发 | 舍弃其内置模型/供应商设置页与重型 Electron 壳 | 遵循 MIT 许可，重点吸收其工作台编排与远端配对防降级/防回环安全模型 |
| **[usage-float](file:///E:/project/maple/tmp/usage-float/README.md)** | MIT | Tauri 2 出 `Setup.exe`/`.msi`/`.dmg` 的极佳交付体验；高密度双半环悬浮球（外圈 5h / 内圈周额度，运行态脉冲角标 + 旁边任务气泡直达原对话）；事件发生时刻锁定历史价格（LiteLLM 价格表）与出口 IP 延迟检测 | 舍弃仅支持 macOS + Claude/Codex 2 个客户端的窄范围 | 遵循 MIT 许可，融合其悬浮球交互密度与价格快照账本思路 |
| **[dsh-pet](file:///E:/project/maple/tmp/dsh-pet/README.md)** | 参考设计 | **三件套资产生产链**（AI 提示词配方 → 源视频 → VP9-Alpha `.webm` / Safari HEVC `.mov`）；Q 弹拖拽甩抛、双击弹弓与**多宠物理碰撞**；工具调用口语化气泡、右键点播/睡觉；**开放本机 HTTP 控制 API 供其他插件把桌宠当“实体嘴替”** | 舍弃多只独立 Electron 透明小窗（多宠同开内存翻倍）与单一宿主绑定 | 吸收其物理手感、`PetPack` 视频管线与开放控制 API 理念 |
| **[Coopanion](file:///E:/project/maple/tmp/Coopanion/README.md)** | **AGPL-3.0** | 仅黑盒借鉴交互思想：高精度鼠标点击穿透租约、全屏游戏/会议智能避让变淡、首启轻量气泡引导、OBS 透明直播舞台、`Setup.exe` + 便携版双包分发 | **严禁**复制/改写任何源码、Cortico 框架、提示词或美术/音频资产；不引入大模型配置页 | **AGPL-3.0 红线：严格黑盒洁净室独立重写** |
| **[wechat-download-api](file:///E:/project/maple/tmp/wechat-download-api/README.md)** | **AGPL-3.0** | **事实澄清**：实为公众号文章抓取与 RSS/多格式导出服务（并非微信聊天协议）。仅黑盒参考其「凭证过期提前 24h/6h Webhook 预警 + 三层限频」工程经验，用于未来可选的**公众号情报订阅扩展插件** | **严禁**误当作微信聊天 Bot 通道，**严禁**复用其 Python FastAPI 源码 | **AGPL-3.0 红线：剥离至可选社区扩展概念，严格洁净室实现** |

---

## 第 3 章：六大角色全景深度分析与独创产品亮点

### 3.1 CEO 视角：战略卡位、止损聚力与商业闭环

1. **只做“中立指挥官控制面”，绝不碰模型网关与供应商配置**
   - 开发者桌面上同时存在 Claude Code、Codex、Antigravity、DeepSeek Harness、OpenCode、Cursor 等多种工具，痛点早已从“有没有模型可用”变成**“谁卡住了需要我批准、哪家额度快见底了、刚才出门回来这 5 个 Agent 各自干到哪一步了”**。
   - 坚持 **“绝不触碰 Agent 配置、API Key 与模型供应商”**，能够消除开发者对桌面常驻工具最敏感的凭证信任顾虑，同时让鹊枢天然兼容 `magpie-nest` 及任意第三方订阅/网关，零冲突共生。
2. **用单核双栖策略保住既有核心用户资产**
   - 原有 `magpie-hud` 用户群只需升级插件，就能平滑衔接独立旗舰端「鹊枢（Magpie Deck）」，不会因换壳丢失任何数据或功能。
3. **双爆点自发传播 + 开源商业分层变现**
   - **传播爆点 A（桌面多宠具身协作）**：不同大模型 Agent 化身为桌面上互相认识的小鹊家族分身，干活时各自忙活、协作时当面折纸飞机传信、卡住时举牌抗议、支持拖进 B站直播间让水友发弹幕投喂。
   - **传播爆点 B（百元手环 + Tailscale 跨机控制）**：不买苹果全家桶也能用小米/华为/OPPO/vivo 手环在通勤路上抬腕批准家里 4090 电脑上的代码测试。
   - **商业与社群分层**：个人非商用通过 Community License v1.0 免费使用全部核心能力；商业公司私有化协同/审计/定制品牌桌宠走商业授权（`2496155694@qq.com` / `https://scale-os.hongmaple.top/`）；开发者进阶模板、`PetPack` 皮肤配方与一对一答疑依托知识星球「枫琳agent社群」运转，商业授权与社群学习边界绝不混淆。

### 3.2 高级产品经理视角：五大黄金闭环与边界铁律

#### 五大黄金闭环（每一环均须端到端跑通）

1. **开箱即见真实世界（30 秒零门槛闭环）**：双击安装 → 托盘常驻 + 桌面浮现精致 HUD 与小鹊 → 3 秒内扫出本机真实 Agent 会话、真实订阅额度与 24h 真实消费；若旧版 `magpie-hud` 存在数据，静默无损导入；若无运行中会话，展示清晰引导卡（支持显式标注 `[演练模式]` 的一键体验，绝不用假数据骗人）。
2. **零打断桌面监控、无失焦批复与精准回跳**：Agent 触发审批或提问 → 对应分身宠物跳起举牌 + HUD 边缘流光变琥珀色 → `Ctrl+Alt+Shift+1..9`（或先按 `Alt+Shift+M` 呼出 5 秒审批层再按 `1..9`，无待批项时绝不拦截数字键，且支持自定义/禁用）不抢走当前 IDE 光标直接批复，或点击卡片输入回复后**真实注入 Agent 队列/Hook** → 点击会话行直接把原 IDE 项目窗口或终端分屏拉到最前。
3. **多桌宠群像社交与跨会话传话可视化**：主宠「小鹊」常驻，活跃 Agent 自动召唤对应颜色/配饰分身宠（最多 6 只同屏）；彼此感知距离、拖拽甩抛物理互撞、气泡 1D 排斥永不重叠；当两个 Agent 通过 MCP `send_message` 或 Swarm 协作时，直观上演「折纸飞机飞递 + 接信工作」动画，全程零大模型 Token 消耗。
4. **Tailscale 多 PC 汇聚 + Flutter 手机 + 全厂商手环接力**：PC 端一键生成加密配对二维码；Flutter 手机端扫码同时纳管多台 PC，聚合看盘、看 Diff、回消息、连远程终端；Android 前台长驻服务确保锁屏实时直连与处置（iOS 因 OS 后台限制默认以「前台直连 + IM/自建 Bark/ntfy 提醒」或「可选零正文加密唤醒推送」覆盖），全厂商手环通过 Tier-1 通用富通知与快捷回复处置（高危命令手环锁死批准按钮），旗舰手环通过 Tier-2 原生微应用提供独立仪表盘与 4 种腕端摩斯震动。
5. **按需懒加载 T3 工作台 + IM 全局接管**：打开工作台面板才按需激活 Git Worktree 并发隔离、隐藏 Ref 无污染检查点回滚、行级流式 Diff 与 `xterm.js` 远程终端；开启 IM 插件即可在微信（企微/客服）、QQ（OneBot/官方）、B站私信里用 `#1` / `@1` 管理所有 PC 上的 Agent。

#### 产品边界铁律（三做三不做）

| 坚持要做（Must Do） | 坚决不做（Strict Non-Goals） |
| :--- | :--- |
| **状态真值绝对诚实**：只有基于事件/Tap/Hook/签到/结构化转录才报 `running`/`waiting`；仅有 `mtime` 永远诚实显示 `unknown` | **不靠猜制造假繁荣**：不拿文件修改时间伪造运行态，不对无价格表模型虚构 `\$0.00` 花费，不在未接通传输层时伪造成功 |
| **零配置侵入复用环境**：直接复用用户本机登录态与 CLI 启动项目 | **绝不触碰供应配置**：不读写修改 `~/.claude/settings.json` 供应商字段、不代管/注入任何模型 API Key |
| **微内核按需插件化**：HUD/桌宠、T3 工作台、IM 总线、穿戴同步均模块化可开关 | **不做卡顿巨兽**：不默认常驻几百兆 Electron，不要求用户自己装 Node/Python 运行环境 |

### 3.3 高级系统架构师视角：单核双栖、纯 Rust 微内核与插件总线

```mermaid
flowchart TB
    subgraph Delivery["正式交付面 (零环境依赖)"]
        PC["PC 独立旗舰安装包 (Tauri 2: NSIS Setup.exe / MSI / DMG / AppImage)"]
        Plugin["Magpie 宿主插件 (magpie-hud: 零降级薄桥接 / 无独立端时局部兜底)"]
        Mobile["Flutter 原生手机端 (Android / iOS + 原生后台保活)"]
        Wear["手环层 (Tier-1 全厂商富通知 + Tier-2 Vela / Harmony / WatchOS)"]
        IM["IM 渠道 (企微/微信客服 + QQ OneBot/官方 + B站私信/直播)"]
    end

    subgraph TauriShell["Tauri 2 原生宿主壳 (apps/desktop-tauri)"]
        Win1["Command Cockpit 窗口 (React + Vite + TS, 按需唤醒)"]
        Win2["每屏双紧凑透明窗 (顶部/边缘 HUD 窗 + 底部 160–220px 桌宠舞台带)"]
        Sys["原生系统服务 (Win32 窗口句柄跳转 / 低冲突热键 / 全屏退让 / 自动更新 / 托盘)"]
    end

    subgraph RustKernel["纯 Rust 模块化微内核 (Cargo Workspace)"]
        Core["magpie-core (TruthEngine / ApprovalGate / UsageLedger / SQLite WAL)"]
        Scan["magpie-scanners & truth & delivery (105+ Agent / 27 扫描 / 真实回写投递)"]
        Mesh["magpie-mesh (Tailscale / mDNS / 隧道发现 + Pinned TLS + Ed25519 双向 WS)"]
        Host["magpie-plugin-host (内置 Trait 注册表 + 外部 JSON-RPC 进程隔离)"]
    end

    subgraph BuiltinModules["可开关 / 懒加载内置插件模块"]
        M1["magpie-pets (多桌宠导演 + PetPack v1 + 开放 HTTP Pet API)"]
        M2["magpie-workbench (portable-pty + 隐藏 Git Ref 快照 + Worktree + 流式 Diff)"]
        M3["magpie-wearable (<512B 压缩协议 + 摩斯震动 + rk>=2 熔断)"]
        M4["magpie-im (企微/QQ OneBot/B站实连客户端 + UID 绑定隔离)"]
    end

    PC --> TauriShell
    TauriShell <-->|"IPC / Localhost Loopback"| RustKernel
    Plugin <-->|"探测 daemon.lock 由 pageservice 鉴权反代共享同核"| Core
    RustKernel <--> BuiltinModules
    Mobile <-->|"WSS P2P + Ed25519"| Mesh
    Mobile <-->|"Kotlin / Swift MethodChannel"| Wear
    M4 <--> IM
```

#### 四大架构止损关键点

1. **真正单核收敛与彻底根治 `magpie-hud` 双开割裂**：
   - **唯一真源收敛**：`magpie-deckd`（可独立 headless 运行也可内嵌于 Tauri 2 壳的纯 Rust 二进制）是长期唯一真核。在 Phase 1 过渡期内，`magpie-hud` 保留原 JS 引擎仅作为未装独立端时的兜底；长期 `magpie-hud` 将复用其已验证的 `lib/desktop.mjs` 版本化下载缓存机制直接拉取/连接同一份 `magpie-deckd` Rust 内核，逐步退役重复维护的 JS 扫描器，并通过 `magpie-hud/corpus/`（107 份真实样本）保证 Rust 100% 行为对齐。
   - **宿主协议零降级代理**：当独立端运行并持有 `~/.magpie-deck/daemon.lock` 时，`magpie-hud` 不再向 `pageservice` 传入 `engine = null`，而是由运行在固定端口（默认 `3477`）的插件本地 `pageservice` 进入**受信任本地 HTTP/SSE 反向代理模式**（在 Node 侧注入 `Authorization: Bearer <daemon.token>`，并严格遵守宿主 `connect-src 'none'`、`Origin: null` / `Access-Control-Allow-Origin: *` 与无 `frame-ancestors` 约束），让 Magpie 宿主侧栏与 `#focus=agents|usage|settings` 面板无损呈现同一套引擎数据与 UI。
   - **无损数据迁移**：首次启动独立端时，自动扫描并无损导入 `~/.magpie-agents/` 下的历史设置、额度与消费账簿。
2. **纯 Rust 模块化替代“半吊子 Node + 裸 wry”**：
   - `tauri` + `rusqlite`（自带捆绑 SQLite WAL）+ `portable-pty` + `rustls` + `tokio-tungstenite` 全部编译进单个跨平台原生二进制，Rust 内核自身常驻内存压低至 `< 25–45 MB`（含 WebView2 共享工作集 `< 100–140 MB`），彻底根除用户侧 Node 版本不兼容与黑框问题。
3. **内外清晰的双轨插件化**：
   - **内置功能全插件化**：桌宠舞台、T3 工作台、IM 总线、穿戴同步、情报雷达均实现统一 Rust `DeckPlugin` Trait，支持在“插件中心”查看启停状态、内存占用、独立开关与配置页。
   - **外部扩展标准协议化**：外部作者不必懂 Rust 也不必编 WASM——写静态 `PetPack`/`Theme` 目录包，或写一个标准 `stdio JSON-RPC`（兼容 MCP 协议规范）的 Node/Python/Go 小进程即可接入；若需自定义 UI 面板，通过声明式 Manifest 挂载到受限 `sandbox="allow-scripts"` iframe 槽。
4. **修复多 PC Mesh TLS 自锁死结**：
   - 彻底废除 v0.1“服务端只听明文 HTTP 却硬拒 HTTP”的自杀逻辑：Daemon 默认采用**零配置本机自签 ECDSA/Ed25519 证书 + 二维码 SHA-256 指纹固定（TOFU Pinning）**作为主轨（在 `100.64.x.y` IP、局域网 Wi-Fi 与 EasyTier 下无需任何域名前置配置即可直连），并支持用户已配好 MagicDNS + HTTPS 时的 `tailscale cert` 作为可选增强，建立真正的端到端加密 `wss://` 双向网格。

### 3.4 高级开发工程师视角：核心工程实现标准

1. **1:1 完整移植 `magpie-hud` 的真实检测、真值与投递能力**
   - 必须把现已验证的 `lib/agents.mjs`（105+ 客户端 + `~/.config/magpie/{applied,wsl}.json` 动态发现）、`lib/sessions.mjs` + `lib/scanners/extra.mjs`（27 类客户端转录与 SQLite 扫描）、`lib/truth/`（DSH/Codex/Claude 事件折叠与 Tap 校验）、`lib/delivery/` + `lib/channel*.mjs` + `lib/claude-hooks.mjs`（真实写入队列、Hook 回调与 CLI 投递）、`lib/usage/`（`usage.jsonl` 优先账簿 + `models.json` 单价 + 多源额度仲裁）与 `lib/intel/`（重置共识、AIHOT/Si Reset/Vendor Status）完整搬入 Rust `crates/`，确保每一条会话与额度真实可靠。
2. **精准窗口前置跳转（`WindowJumpResolver`）**
   - 点击任意会话卡片的「回到会话」，按三层优先级精准拉起：`① IDE 类` 匹配包含工程名的顶层窗口句柄（Win32 `EnumWindows` + `AllowSetForegroundWindow`），未找到则安全调用 `--reuse-window`；`② 终端托管类` 回溯父进程树识别 `WindowsTerminal` / `WezTerm` / `Alacritty` / `iTerm2` / `tmux`，先切到精确 Pane/Tab 再前置终端窗口；`③ 远端节点类` 自动切入主控台对应的远程 PTY / 实时转录流视图。
3. **每屏双紧凑透明窗架构与低冲突热键**
   - 借鉴 `magpie-hud/desktop-rust` 已验证的紧凑边框方案，坚决不用覆盖 4K 全屏的透明 WebView2 窗口，而是每显示器采用**「顶部/边缘紧凑 HUD 窗 + 底部 160–220px 紧凑桌宠舞台带」**（多宠在底部舞台带走动、碰撞与传递纸飞机，仅在用户主动拖拽高抛瞬间动态扩高、松手立即回缩），消除全屏 DWM 表面显存暴涨。
   - 窗口默认开启点击穿透与 `WS_EX_NOACTIVATE`（Windows 上结合 `WM_NCHITTEST` 与紧凑 `HitRect[]` 实现零吞点击延迟，按住右 `Ctrl` 临时锁定）；快捷审批采用低冲突默认组合 **`Ctrl+Alt+Shift+1..9`（或两段式 `Alt+Shift+M` 呼出 5 秒选择层后再按 `1..9`）**，仅在有待批项时动态注册，支持完整自定义与一键关闭，绝不抢占 IDE 光标或 `Alt+1..9` 原生快捷键。
4. **真 `portable-pty` 与零污染隐藏 Git Ref 快照**
   - 彻底替换 `spawn` 管道伪终端，使用 `portable-pty`（Windows ConPTY / Unix PTY）配合 `2 MiB` 环形字节缓冲与游标增量重连；Turn 结束时通过临时 `GIT_INDEX_FILE` 将工作区快照写入隐藏引用 `refs/magpie-deck/checkpoints/<session>/<seq>`，零污染用户 `git status` 与 `git log`。
5. **72h 零泄漏与增量尾部游标**
   - 所有热路径缓冲严格采用定长环形结构，大转录文件使用 `{ inode, size, offset, partialLine }` 增量游标 `seek + read`，杜绝全量读取几十 MB JSONL 文件导致的内存飙升。

### 3.5 高级 UI/UX 设计师视角：回归并超越 Obsidian / Ceramic 审美巅峰

1. **全面继承升级 `magpie-hud` 视觉体系**
   - 以 `Obsidian`（深岩 `#141518` / `#1c1d22` / 1px 微弱内高光）与 `Ceramic`（釉白 `#f4f5f8` / `#ffffff`）为唯一审美基准，全局强制 `tabular-nums` 等宽数字对齐、12/10/7 圆角层级、克制微动效与柔和玻璃通透感，**彻底清零测试按钮、刺眼霓虹框与纯文本丑表格**。
2. **四态灵动 HUD 精细重构**
   - **`bar`（顶部灵动药丸）** & **`notch`（刘海双翼）**：顶部极细语义流光呼吸条（绿色 `< 70%`、琥珀 `70–90%`、珊瑚 `> 90%`，Agent 干活时呼吸加快），悬浮顺滑展开单卡审批与会话摘要；
   - **`orb`（双半环悬浮星体）**：左半环 5 小时额度、右半环周额度，中心脉冲数字标出运行中任务数，旁侧轻量浮出活跃任务气泡；
   - **`dock`（侧边磁吸竖条）**：拖拽贴左右边缘 0ms 自适应变形为纵向图标进度环。
3. **多桌宠群像舞台双轨视觉设计**
   - **默认轻量化精修编队**：主宠「小鹊」（`84px`）与 Agent 伙伴分身（`68px`，按客户端佩戴不同配色领巾/工牌，如 Claude 琥珀、Codex 靛蓝、DSH 翡翠），拥有流畅关键帧与眼神交互；支持一键导入 `PetPack v1` 高清透明视频形象。
   - **空间防打扰规范**：底部 1D 排斥轨道确保任何两只桌宠的气泡永不重叠遮挡；全屏游戏/会议或高强度连续敲代码 >15 秒触发「心流护盾」，集体降透明度并收起非阻塞闲聊。
4. **桌面主控台（Command Cockpit）信息架构**
   - 左侧极简窄栏切换：**总览**（多 PC 节点胶囊 + 待处理审批 + 活跃会话 + 额度概况）· **会话与工作台**（按需展开文件树、流式 Diff、Checkpoint 时间轴、Worktree、终端）· **用量与情报**（同心环、柱状图、模型成本排行、3D 热敏交接小票、官方重置雷达）· **桌宠舞台与衣橱** · **跨端网格与穿戴**（二维码配对、Tailscale 节点、手环规则）· **IM 机器人** · **插件中心** · **设置与更新**。
5. **移动端与手环“3 秒一瞥”交互**
   - Flutter 手机端采用手势优先卡片（左滑拒绝 / 右滑低危批准，高危强制弹出 Diff 对比页 + 指纹/面容确认），底部原生键盘快捷栏常驻 `Ctrl+C / Tab / Esc / y / n`。
   - 手环端采用纯黑 `#000000` OLED 省电基底 + 超大安全点击区 + 高危操作物理隐藏「批准」按钮。

### 3.6 终端用户视角与五大超越预期创新

- **典型用户爽点**：多机极客在一屏内统筹家里 4090 与公司工作站的所有 Agent，不用在十几个终端之间切来切去；Tech Lead 戴着普通百元小米/华为手环在地铁上就能震动看清任务状态、放行低危测试、拦截高危命令；B站技术主播一键开启隐私脱敏 OBS 舞台，让弹幕喂养一群赛博小鹊陪自己写代码。
- **五大超越预期独创设计**：
  1. **跨端单调栅栏锁 + 高危手环熔断闸**：多端并发收到同一审批时，任一端批复后全端毫秒消卡（防重复误批下一条）；静态 AST/正则识别高危命令时物理禁用手环与 IM 的快速批准键。
  2. **离席值守「3D 热敏交接小票 2.0」**：锁屏离开或下班回来，小鹊递出一张带物理光影可拖拽的热敏算力小票，汇总多机 Agent 成果、文件改动、缓存省钱倍率与待复核项，一键存长图分享。
  3. **「心流护盾」自适应退避**：探测系统全屏状态与输入速率，专注编码/打游戏/投屏演示时自动半隐退避，绝不做“屏幕牛皮癣”。
  4. **「B站/OBS 赛博养宠直播剧场」**：自带脱敏出口与透明 OBS 浏览器源，弹幕物理隔断绝不能触碰任何审批或终端，只允许投喂与互动。
  5. **「腕上触觉摩斯语言（Tier-2 旗舰腕端 + 手机本机震动）」**：在支持原生触觉 API 的 Tier-2 腕端微应用（小米 Vela / 华为 Wear Engine / Apple Watch）及手机本机侧提供 4 种可辨识震动波形（完成轻弹 / 待批短-短-长 / 高危三长脉冲 / 纸飞机双连振），不看屏幕也能盲判状态；Tier-1 通用手环则诚实依赖系统默认通知震动与高信号标题摘要。

---

## 第 4 章：核心子系统详细技术规约（Engineering Specs）

### 4.1 全新纯 Rust + Tauri 2 目录蓝图（`magpie-deck/`）

```text
magpie-deck/
├── Cargo.toml                        # 纯 Rust Cargo Workspace
├── crates/
│   ├── magpie-contracts/             # 共享类型、JSON Schema、误差码、诚实性校验器
│   ├── magpie-core/                  # rusqlite WAL 账本、事件总线、单调审批栅栏、配置迁移 (~/.magpie-agents)
│   ├── magpie-scanners/              # 1:1 移植 105+ Agent 动态检测 + 27 类增量游标扫描器
│   ├── magpie-truth/                 # DSH / Codex / Claude 事件折叠与 Tap 真值引擎
│   ├── magpie-delivery/              # 真实队列/Hook/CLI 回写投递与启动器
│   ├── magpie-usage/                 # usage.jsonl 账簿 + models.json 单价快照 + 多源额度仲裁
│   ├── magpie-intel/                 # 官方重置雷达、AI 日报与羊毛共识引擎
│   ├── magpie-plugin-host/           # 内置 Trait 注册表 + 外部 JSON-RPC 进程网关
│   ├── magpie-pets/                  # 多桌宠编队状态机、1D 排斥物理、零 LLM 台词导演、PetPack 解析
│   ├── magpie-workbench/             # portable-pty + 隐藏 Git Ref 快照 + Worktree + 流式 Diff
│   ├── magpie-mesh/                  # Tailscale/mDNS/隧道探测 + Pinned TLS + Ed25519 双向网格
│   ├── magpie-wearable/              # <512B 压缩帧、摩斯震动词典、高危熔断规则
│   └── magpie-im/                    # 企微/客服、QQ OneBot v11 WS/官方、B站私信/直播弹幕真客户端
├── apps/
│   ├── desktop-tauri/                # Tauri 2 主工程 (NSIS/MSI/DMG/AppImage + Updater + 透明舞台 + Win32跳转)
│   ├── cockpit-ui/                   # Vite + React + TypeScript (Obsidian/Ceramic Cockpit + HUD + 多宠舞台 + xterm.js)
│   ├── mobile-flutter/               # Flutter 原生跨端 App (Android Kotlin 保活+穿戴桥 / iOS Swift Watch桥)
│   ├── wear-vela/                    # 小米 Vela 快应用微端 (真 @system.interconnect)
│   ├── wear-harmony/                 # 华为 HarmonyOS Wear Engine 微端
│   └── wear-watchos/                 # Apple Watch (WatchConnectivity + ActivityKit)
├── docs/                             # maple-strike 零构建双语静态官网
├── scripts/                          # CI 诚实检查、合规门禁、双轨发版脚本
└── LICENSE / THIRD-PARTY-NOTICES.md / CONTRIBUTING.md / CONTRIBUTING.zh-CN.md
```

### 4.2 PC 安装、更新、卸载全生命周期设计（彻底告别脚本安装）

| 生命周期环节 | Windows 实现标准 | macOS / Linux 实现标准 | 关键体验承诺 |
| :--- | :--- | :--- | :--- |
| **首次安装** | Tauri 2 Bundler 生成 **NSIS `MagpieDeck-x.y.z-x64-setup.exe`** + `.msi` + 可选免安装便携 `.zip`（Phase 1 本地优先实测交付；同步规划 OSS 代码签名与 `winget`，未签名过渡期提供 SHA-256 校验与 SmartScreen 放行指引） | GitHub Actions CI 构建 macOS `.dmg`（无 Apple Developer 公证前明标未公证指引）与 Linux `.AppImage` + `.deb` | **零 Node.js / Rust 环境依赖**，10–15 MB 单包秒装；自动注册桌面快捷方式、开始菜单、可选开机自启 |
| **冷启动与托盘** | 双击图标直接启动单实例原生二进制（无黑框），后台拉起本地控制面 + 系统托盘 + 紧凑透明舞台 | 同左；系统托盘 / 菜单栏常驻图标，关闭主控台窗口不杀后台与 HUD | 首屏渲染 `< 600ms`，3 秒内呈现本机真实会话与额度；自动读取迁移 `~/.magpie-agents` 旧数据 |
| **应用内自动更新** | `tauri-plugin-updater` 校验 Ed25519 签名清单（主源 GitHub Releases，支持用户在设置中填写自定义镜像/反代根地址，不悬空承诺未部署的固定 CDN） | 同左；后台静默下载，提示“重启完成更新”，自动回滚坏包 | 保留全部 `~/.magpie-deck` 数据、配对设备与皮肤包 |
| **正规安全卸载** | 注册系统「设置 → 应用 → Magpie Deck → 卸载」；NSIS 卸载向导先优雅停止托盘进程，提供勾选框**「保留个人历史账本与配对配置（默认勾选）」** | macOS 移入废纸篓或 CLI 清理；Linux `apt remove`（区分 `remove` 与 `purge`） | 绝不留残余后台锁死文件，绝不误删用户工作区或 Agent 自身配置 |

### 4.3 `magpie-hud` 插件无损双栖桥接修复规约（严格对齐宿主协议）

核对 [lib/pageservice.mjs](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/lib/pageservice.mjs#L1-L25)、[page/loader.js](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/page/loader.js#L4-L11) 与 [package.json](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/package.json#L64-L85) 后，宿主真实协议约束为：`connect-src 'none'` 沙箱帧、`loader.js` 通过 `location.replace(magpie.service)` 跳转至 `3477` 固定端口、严禁嵌套子 iframe、要求 `Origin` 缺失或 `"null"` + `Access-Control-Allow-Origin: *` + 无 `frame-ancestors`、且依靠 `#focus=agents|usage|settings` 定位面板槽。因此正式桥接规约修订如下：
1. **独立端已运行（`daemon.lock` 握手成功）**：
   - 10 个 MCP 工具（`list_sessions`、`send_message`、`start_session`、`get_message`、`list_quotas`、`get_usage_summary`、`update_hud_settings`、`get_reset_radar`、`get_ai_briefing`、`get_free_token_deals`）经本地 Bearer Token 转发给 `magpie-deckd` 内核。
   - **关键修复（本地鉴权反向代理模式）**：[plugins/magpie-hud/index.mjs](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/index.mjs#L48-L52) **不再向 `startPageService` 传入 `engine = null`**，也不把浏览器帧直接重定向去需要 Bearer Token 的 `magpie-deckd` 端口。由插件本地 `pageservice` 继续监听宿主约定的 `3477` 端口，作为受信任的**本地 HTTP/SSE 鉴权反代**——在 Node 侧自动注入 `Authorization: Bearer <daemon.token>` 转发 `/api/*`、SSE 事件流与同款 Obsidian/Ceramic 嵌入页至 `magpie-deckd`，并在响应头原样保留宿主所需的 CSP/CORS/无 `frame-ancestors` 规则与 `#focus=` 路由，顶部展示 `[已连接至鹊枢桌面端]` 徽标。
2. **未安装或未启动独立端**：Phase 1 过渡期内 `magpie-hud` 保持原版自包含引擎独立运行；长期通过复用 `lib/desktop.mjs` 版本化缓存机制收敛到共享同一 `magpie-deckd` Rust 二进制，消除双语言漂移。

### 4.4 `rusqlite` WAL 核心数据结构与诚实性约束

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS mesh_peers (
  environment_id TEXT PRIMARY KEY,
  host_label     TEXT NOT NULL,
  public_key_hex TEXT NOT NULL,
  tls_pin_sha256 TEXT NOT NULL, -- 固定 TLS 证书指纹，允许 Tailscale / LAN 自签证书安全连接
  routes_json    TEXT NOT NULL, -- [{"type":"tailscale"|"mdns"|"custom","url":"wss://...","latencyMs":18}]
  trust_hash     TEXT NOT NULL,
  last_seen_at   INTEGER NOT NULL,
  created_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
  session_id     TEXT PRIMARY KEY,
  environment_id TEXT NOT NULL,
  client         TEXT NOT NULL,
  origin_mode    TEXT NOT NULL CHECK (origin_mode IN ('attached-external', 'managed-deck')),
  title          TEXT NOT NULL,
  project_path   TEXT NOT NULL,
  worktree_path  TEXT,
  phase          TEXT NOT NULL CHECK (phase IN ('running', 'waiting', 'idle', 'ended', 'unknown')),
  source_kind    TEXT NOT NULL CHECK (source_kind IN ('events', 'tap', 'registry', 'transcript', 'mtime', 'none')),
  verified       INTEGER NOT NULL CHECK (verified IN (0, 1)),
  unknown_reason TEXT,
  last_seq       INTEGER NOT NULL DEFAULT 0,
  updated_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS approval_asks (
  ask_id         TEXT PRIMARY KEY,
  session_id     TEXT NOT NULL,
  environment_id TEXT NOT NULL,
  kind           TEXT NOT NULL CHECK (kind IN ('approval', 'question', 'plan-review')),
  fence_token    INTEGER NOT NULL, -- 单调递增防并发重放
  tool_name      TEXT NOT NULL,
  summary        TEXT NOT NULL,
  raw_args       TEXT NOT NULL,
  risk_level     TEXT NOT NULL CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
  status         TEXT NOT NULL CHECK (status IN ('pending', 'resolved', 'expired')),
  decision_json  TEXT,
  created_at     INTEGER NOT NULL,
  expires_at     INTEGER NOT NULL,
  resolved_at    INTEGER
);

CREATE TABLE IF NOT EXISTS usage_ledger (
  entry_id       TEXT PRIMARY KEY,
  session_id     TEXT NOT NULL,
  provider       TEXT NOT NULL,
  model          TEXT NOT NULL,
  tokens_in      INTEGER NOT NULL DEFAULT 0,
  tokens_out     INTEGER NOT NULL DEFAULT 0,
  cache_read     INTEGER NOT NULL DEFAULT 0,
  cache_write    INTEGER NOT NULL DEFAULT 0,
  cost_usd       REAL,
  cost_quality   TEXT NOT NULL CHECK (cost_quality IN ('exact', 'backfilled', 'approximate', 'unknown')),
  price_snap_at  TEXT,
  observed_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS im_bindings (
  binding_id     TEXT PRIMARY KEY,
  channel        TEXT NOT NULL CHECK (channel IN ('wecom', 'wechat-kf', 'qq-official', 'qq-onebot', 'bilibili-dm')),
  external_uid   TEXT NOT NULL,
  display_name   TEXT NOT NULL,
  can_decide     INTEGER NOT NULL DEFAULT 1,
  bound_at       INTEGER NOT NULL,
  UNIQUE(channel, external_uid)
);
```

- **硬约束**：`sessions` 插入/更新层强制校验：当 `source_kind = 'mtime'` 时，`phase` 必须为 `'unknown'` 且 `verified = 0`，违反即在编译/单元测试与运行时拦截。

### 4.5 真双向 Tailscale / mDNS / 隧道 P2P Mesh 协议

```mermaid
sequenceDiagram
    participant Phone as "Flutter 手机端 / 主控 PC"
    participant HomePC as "家里 PC (Tailscale 100.64.0.10)"
    participant WorkPC as "公司 PC (Tailscale 100.64.0.22)"

    Note over HomePC,WorkPC: 启动自动探测 C:\Program Files\Tailscale\tailscale.exe status --json 与 LAN mDNS
    Note over HomePC,WorkPC: 默认生成自签 ECDSA/Ed25519 TLS 证书并固定 tls_pin_sha256 (若已配 MagicDNS+HTTPS 可选 tailscale cert)
    Phone->>HomePC: 扫描配对二维码 (#pair 含 envId + Ed25519 公钥 + tlsPin + 一次性密钥)
    Phone->>HomePC: WSS /mesh/v1 (校验证书指纹 + Ed25519 挑战签名)
    HomePC-->>Phone: 同步本机节点 + 已配对 WorkPC 拓扑与双向路由
    Phone->>WorkPC: 直连 WSS 100.64.0.22 (零云端中转)
    HomePC->>WorkPC: 主控 PC MeshClient 主动双向长连汇聚远端会话与待批队列
    WorkPC-->>Phone: 推送 Ask(askId="a88", fenceToken=42, risk="low")
    WorkPC-->>HomePC: 同步推送给家里桌面小鹊举牌提醒
    Phone->>WorkPC: DecideAsk(askId="a88", fenceToken=42, action="allow-once", sig=Ed25519)
    WorkPC->>WorkPC: 原子校验 fenceToken==42 -> 真实回写 Agent 队列/Hook -> 置为 resolved
    WorkPC-->>Phone: AskResolved(askId="a88")
    WorkPC-->>HomePC: 广播 AskResolved -> 家里 PC 桌面卡片毫秒消隐
```

- **核心纠偏点**：
  1. **Pinned 自签 TLS 为默认主轨，原生双端通信**：`magpie-mesh` 默认使用**零配置自签证书 + 二维码 SHA-256 指纹固定（TOFU Pinning）**（无需用户申请域名或开启 MagicDNS HTTPS），`tailscale cert` 仅作为可选增强；同时运行 **WSS 服务端** 和 **Peer WebSocket 客户端连接池**，主控 PC 可像手机一样实时汇聚所有配对 PC 的会话与额度。
  2. **防降级与防回环**：所有远端配对秘密只写在 URL Fragment（`#pair=...`），连接时严禁从 `wss://` 回落明文 `http://`，且校验远端返回的 `environmentId` 与配对公钥指纹完全一致，严禁错误回环连向客户端自身的 `127.0.0.1`。
  3. **诚实解决 iOS 锁屏与后台长连的 OS 限制**：iOS 系统严格限制第三方 App 在切后台/锁屏后保持 WebSocket 长连接（10–30 秒即挂起）。因此明确双轨方案——① **严格零云端模式**：锁屏实时 WSS 常驻仅限 Android（Foreground Service + 电池白名单引导），iOS 处于前台时直连，锁屏期间通过 IM 频道或用户自建 Bark/ntfy 接收提醒再唤起 App；② **可选 iOS 锁屏唤醒模式**：仅发送不含任何代码/摘要/路径的**零正文加密唤醒推送**，由 `NotificationServiceExtension` 醒来后直连 Tailscale PC WSS 拉取完整审批内容。

### 4.6 Flutter 移动端 + 全厂商手环双层架构

1. **Flutter 移动端核心界面（原生性能 + Obsidian/Ceramic 皮肤）**
   - **多机驾驶舱页**：顶部横向主机胶囊（`[全部]` / `[家里-4090]` / `[公司工作站]`），展示汇总运行数、待批卡与最低剩余额度环。
   - **待批与安全确认页**：支持左右滑动批复低/中危审批；高危命令（`high/critical`）展示高亮风险原因与受影响指令/Diff 预览，强制弹出生物识别（指纹/面容）二次确认。
   - **实时会话与远程终端页**：流式渲染对话气泡、增量折叠 Diff、以及带 `Ctrl+C / Tab / Esc / ↑ / ↓ / y / n` 快捷键盘条的 `xterm` 远程交互终端。
   - **配对与穿戴设置页**：内置原生摄像头扫码配对 Tailscale/LAN 节点、管理 Android 前台长驻保活服务（及 iOS 锁屏唤醒策略配置）、查看手环当前分层支持能力。
2. **全厂商手环双层适配矩阵（严格区分通用通知与原生腕端）**

| 厂商 / 生态 | 适配层级 | 真实通道实现与硬件边界 | 腕端交互与安全行为 |
| :--- | :--- | :--- | :--- |
| **所有支持手机通知镜像的手环**（含佳明/基础款手环） | **Tier 1A 通用高信号通知（100% 覆盖）** | Android 前台长驻服务推送高信号标题与精简摘要（注：Android `setVibrationPattern` 仅震手机、通常不透传至第三方手环，故不虚构自定义腕上波形） | 手环按系统默认通知震动亮屏显示 `[4090·Claude] 待批: npm test` 或 `[高危拦截] 请回手机/PC确认`，零成本全覆盖 |
| **支持 Android 快捷回复的手环/手表**（小米/红米/OPPO/vivo/荣耀/三星等兼容机型） | **Tier 1B 快捷回复与按钮桥** | 优先采用 `NotificationCompat.MessagingStyle` + `RemoteInput` 预设短语回复（如 `批准` / `拒绝` / 自定义文本），并附带 `Action` 按钮作渐进增强 | 抬腕通过预设短语或语音转文字即可触发真实回写审批；`rk >= 2` 高危命令剥离快捷批准项仅允许 `拒绝` |
| **小米手环 8 Pro / 9 / 10 & 小米手表** | **Tier 2 Vela 快应用微端** | Android Kotlin 原生模块实连小米 `@system.interconnect` 通信通道 + 腕端真 `vibrator` 接口 | `< 512B` 极简帧渲染独立腕端看板（忙碌数、最低额度、待批按钮）+ **4 种真腕上摩斯震动波形** |
| **华为手环 / Watch GT / Watch 系列** | **Tier 2 Wear Engine 微端** | Android Kotlin 集成 Huawei Wear Engine P2P SDK（非华为手机自动平滑降级回 Tier 1） | 独立 ArkTS 腕端卡片状态同步 + 按钮批复 + **腕上独立震动波形** |
| **Apple Watch（watchOS 10+）** | **Tier 2 原生 Swift 扩展** | `WatchConnectivity`（`WCSession`）+ iOS `ActivityKit` 灵动岛（配合零正文唤醒或前台同步） | 抬腕语音发新任务直达指定 PC Agent、表盘复杂功能显示额度环、一键批准低危任务 + `WKHapticType` 触觉区分 |

- **腕端统一压缩帧（`< 512 Bytes`）与触觉波形分工**：
  - 报文结构：`{"v":1,"ts":...,"busy":2,"qMin":34,"ask":{"id":"a88","ft":42,"nd":"4090","ag":"claude","rk":1,"sm":"Run npm test"}}`（`rk >= 2` 强制腕端锁止批准）。
  - 4 种触觉波形：`[60]`（任务完成轻弹）、`[80,90,80,90,220]`（低/中危待批短-短-长）、`[280,80,280,80,280]`（高危/额度 <10% 三长振）、`[45,70,45]`（跨会话纸飞机协作双轻振）——**仅承诺运行于手机端本机震动及 Tier-2 原生腕端 App**。

### 4.7 多桌宠导演机、`PetPack v1` 与开放控制 API

```mermaid
stateDiagram-v2
    [*] --> IdleRoam: "Stage init (Pip + active companions)"
    IdleRoam --> WorkingTool: "Session running (read tool name)"
    WorkingTool --> IdleRoam: "Turn completed"
    WorkingTool --> PaperPlaneCollab: "MCP send_message / Swarm mention"
    PaperPlaneCollab --> WorkingTool: "Bezier plane flight & bubble done"
    WorkingTool --> NeedsYouAlert: "ApprovalAsk or Question arrives"
    IdleRoam --> NeedsYouAlert: "Local or cross-PC Ask arrives"
    NeedsYouAlert --> HappyCelebrate: "Approved or succeeded"
    HappyCelebrate --> IdleRoam: "Celebration finished (2.5s)"
    IdleRoam --> SocialEncounter: "Two pets distance < 64px & cooldown ready"
    SocialEncounter --> IdleRoam: "Greeting / soft bounce finished"
    IdleRoam --> FocusShieldQuiet: "Fullscreen or rapid typing > 60 WPM"
    FocusShieldQuiet --> IdleRoam: "Input idle > 8s or exit fullscreen"
    IdleRoam --> Sleeping: "Night DND or idle > 15 min"
```

- **互相知晓与协作**：每当两个会话间触发 `send_message` 或 `@mention`，发起方宠物在舞台上折叠出对应颜色纸飞机沿贝塞尔曲线飞向接收方宠物，双方同步弹出脱敏任务气泡（如「已将测试清单递交 `[4090 · Codex]`」）；日常空闲时基于「每 15 分钟至多 1 次」的防打扰预算触发物理碰撞、互道问候、主宠巡检提醒额度等零 LLM 剧本。
- **双轨资产 `PetPack v1` 与视频功耗策略**：默认自带极轻精修 SVG Rig/Lottie 编队；同时支持导入 `PetPack v1` 透明视频包（`assets/webm/` VP9-Alpha + `assets/mov/` HEVC）。**功耗护栏**：空闲态宠物自动冻结为静态首帧或轻量 SVG 关键帧，仅在当前有活跃表演/互动时按需解码单路视频流，严禁多宠同时在后台空转解码。
- **开放本机 HTTP Pet Control API**：允许任何外部插件或用户脚本调用 `POST /api/pets/say`、`POST /api/pets/emote`、`GET /api/pets/state` 让小鹊说话或演动画（受白名单与速率限制保护，且可选择挂载可选社区插件 `@community/pet-ollama-chat` 开启本地自由闲聊）。

### 4.8 T3 级按需工作台与 IM Bot 真传输总线

1. **T3 级工作台（`magpie-workbench`，严守双零干涉）**：
   - **启动/恢复/中断会话**：调用用户本机已有 CLI 二进制（`claude` / `codex` / `opencode` / `gemini` / `qwen` / `dsh`），原样继承用户本地登录态与供应商配置，绝不注入任何 `*_API_KEY` 环境变量。
   - **Git Worktree 并发舱**：一键为同一仓库派生 `.magpie-worktrees/<slug>` 让多个 Agent 并行干活互不踩踏，审查无误后合并。
   - **隐藏引用 Checkpoints**：异步用独立临时 `GIT_INDEX_FILE` 提交至 `refs/magpie-deck/checkpoints/<sessionId>/<turn>`，保留完整未追踪文件快照且完全不污染用户暂存区与提交历史。
   - **真交互 PTY**：`portable-pty` 托管交互终端 + `xterm.js` 渲染 + `2 MiB` 环形字节缓冲断点续传。
2. **IM Bot 真传输总线（`magpie-im`）**：
   - **微信**：官方 **企微自建应用（接收解密回调 + 主动推 `template_card` 交互按钮）/ 微信客服** 为默认主通道（微信原 App 内像好友一样收卡批复、零封号）；**公网回调入口方案**：明确企微/微信客服强制要求公网 HTTPS 回调 URL，软件内提供三种开箱接入指引——① `Tailscale Funnel` 零配置公网穿透、② Cloudflare Tunnel、③ 配套开源一键部署的 Cloudflare Worker / VPS 签名透传脚本；同时提供标准 `OneBot / HTTP Callback` 网关适配器供高级用户自接个人号。
   - **QQ**：原生实现 **OneBot v11 正/反向 WebSocket 长连接客户端**（直连 NapCatQQ / Lagrange.Core）与 **QQ 官方机器人 OpenAPI WebSocket 网关**。
   - **B站**：原生实现 **B站直播弹幕 WebSocket 客户端**（仅驱动透明 OBS 多桌宠舞台动画，物理切断审批与会话控制路由）；以及 **B站私信轮询与回复发送器（显式标记为 `[实验性 / 非官方协议]`**，依赖主号 `SESSDATA` Cookie 轮询，强制内置凭证过期预警、严格退避限频与风控免责提示，不作为企业级 SLA 主通道）。
   - **统一安全闸门**：所有渠道首次启用必须在 PC 面板生成 6 位一次性验证码在私聊发送 `/bind <code>` 完成 UID 强绑定；**群聊默认禁用一切批准与会话修改权限**，高危命令 `rk >= 2` 禁止在 IM 一键批准。

---

## 第 5 章：性能、安全与隐私硬指标（SLAs & Budgets）

| 监控维度 | v2.0 目标基线（Target SLA） | 熔断红线（Hard Cap） | 工程保障手段 |
| :--- | :--- | :--- | :--- |
| **PC 安装包体积** | `10 – 15 MB`（Win NSIS / macOS DMG） | `> 28 MB` 须专项审计 | 纯 Rust + Tauri 2 系统 WebView 复用 + 轻量默认桌宠编队（视频包按需导入） |
| **Rust 核心常驻内存** | 空闲 `< 25 MB` · 活跃 `< 45 MB` | `> 90 MB` | 无 GC 开销、`rusqlite` 预编译语句池、增量尾扫游标、工作台懒加载 |
| **桌面整体内存（含 WebView2）** | `< 100 – 140 MB`（共享工作集，含 2 个紧凑透明窗） | `> 200 MB` | 紧凑顶部 HUD + 底部桌宠带替代 4K 全屏 WebView2；主控台关闭即释放渲染树；空闲视频冻结帧 |
| **桌面舞台空闲功耗** | `< 0.5%` CPU · `0 fps` 重绘 | 静止状态连续渲染 | 仅当动画、拖拽或脉冲激活时开启帧时钟 |
| **72 小时连续浸泡漂移** | `< +8 MB`（相对第 1 小时基线） | `> +20 MB` 判为回归失败 | 全链路定长 `RingBuffer`、SQLite `wal_checkpoint(TRUNCATE)`、CI 压缩浸泡门禁 |
| **跨机 Tailscale 审批延迟** | 局域网 `< 40 ms` · Tailscale `< 150 ms` | `> 1500 ms` | 长连接池 + Ed25519 轻量帧校验 + Pinned TLS |
| **手环同步报文体积** | `< 380 Bytes`（典型） | 绝对上限 `< 512 Bytes` | 短字段映射 + 仅下发最高优先级待批摘要 |

---

## 第 6 章：`maple-strike` 8 项开源规范完整对齐清单

未来 `magpie-deck` 独立仓库从建仓与首个 GA 版本起，100% 严格对齐全局 **`maple-strike` 8 项开源规范**：

1. **开源协议**：采用专属 **Community License v1.0**（Part I: PolyForm Noncommercial License 1.0.0 + Part II: 强制署名与上游链接、商用须联系作者付费授权、禁止违法用途、免责声明与第三方组件声明，英文正文为准 + 中文参考译文），配套 `THIRD-PARTY-NOTICES.md`（完整列出 Apache-2.0 / MIT 开源致谢并严守 AGPL-3.0 洁净室隔离）；全部子包 `package.json` 写为 `"license": "SEE LICENSE IN LICENSE"` 且每个发布子包均内置 `LICENSE`。
2. **作者与联系方式（全仓统一、零错字门禁）**：
   - 作者：**鸿枫 / hongmaple**（版权行：`鸿枫 (hongmaple)`）
   - 官网：https://scale-os.hongmaple.top/
   - 商业授权邮箱：`2496155694@qq.com` · 作者微信号：`mapleCx330` · 作者 QQ：`2496155694`
   - QQ 群：`628043364`（注明**仅限技术交流**，商业授权请走邮箱、官网或联系作者微信/QQ）
   - Twitter / X：https://x.com/hongmaple0820 · B站：https://space.bilibili.com/435181713
   - 微信公众号：**「鸿枫技术栈」**（从 `E:\project\maple\memloom\docs\assets\wechat-public.jpg` 同步至 `docs/assets/wechat-public.jpg`，展示禁用 `loading="lazy"`、支持灯箱放大及 `raw.githubusercontent.com` 回退）
   - 附 GitHub 上游链接（仅在需要或已有 Gitee 仓库时附 Gitee 镜像链接）。
3. **知识星球内容规范（「枫琳agent社群」）**：
   - 社群名称：**「枫琳agent社群」**（星主：夏韵鸿枫 / 鸿枫），链接 https://t.zsxq.com/6T5Eq ，年费 **¥99/年**（`¥99/year`），源二维码 `E:\project\maple\memloom\docs\assets\zsxq.jpg` 同步至 `docs/assets/zsxq.jpg`。
   - 统一四大核心权益：专属技能包和配置模板 / 深度实战案例拆解 / 社区专家 1v1 答疑 / 新功能优先体验权（EN: Exclusive skill packs & config templates / Deep real-world case study breakdowns / 1v1 Q&A with community experts / Early access to new features）。
   - 三份 README 独立设节展示权益、直链与居中二维码（`width="220"`）；静态官网采用等宽双栏卡片，禁用 `loading="lazy"`、保持自然竖图比例、支持灯箱放大及 raw 回退。**严禁混淆边界**：明确声明知识星球为个人进阶学习社群，不等同于商业授权。
4. **自愿打赏规范**：从 `E:\project\maple\maple-strike\docs\assets\` 引入 `wxPay.jpg` 与 `zfb.jpg` 至 `docs/assets/`，在 README 与静态官网以等高白底卡片展示微信/支付宝赞赏入口（禁用 `loading="lazy"`、保持自然比例、支持灯箱放大与 raw 回退），明确标注完全自愿，不影响非商用许可权利。
5. **平台默认双语 README 与多方式安装**：`.github/README.md`（英文默认）+ `.github/README.zh-CN.md` 供 GitHub 展示；根目录 `README.md`（简体中文默认并互链 `.github/README.md`，不冗余放 `README.zh-CN.md`）供国内平台展示；安装章节完整覆盖 **原生安装包（Setup.exe / DMG / AppImage）、包管理器（winget / brew）、GitHub Releases 离线便携包 + 脚本安装、以及源码构建** 4 种路径。
6. **静态官网与 GitHub Pages 自动部署**：在 `docs/` 构建零构建、默认英文、支持 `EN / 中文` 与暗/亮色切换的静态官网（`index.html`、`site.css`、`site.js`、`.nojekyll`），含截图灯箱、多方式安装器、核心特性、知识星球 + 自愿赞赏双栏区与许可声明；配置 `.github/workflows/pages.yml` 自动部署并确保 `file://` 本地直开可用。
7. **开源社区与 PR 套件**：配套双语 `CONTRIBUTING.md` + `CONTRIBUTING.zh-CN.md`、`.github/PULL_REQUEST_TEMPLATE.md`（含 AGPL 洁净室核查项）及 `.github/ISSUE_TEMPLATE/{bug_report,feature_request}.md`。
8. **产品内置中英双语与双轨发版套件**：PC UI、HUD、多桌宠台词、Flutter 移动端、手环模板与 IM 机器人开箱支持 `en / zh` 切换；配套全平台双轨发版流水线（Tauri 2 全平台构建签名 + `tauri-plugin-updater` 更新清单 + GitHub Releases 资产上传 + SHA-256 校验 + Windows 系统代理自动继承与 `gh` 幂等重试）。

---

## 第 7 章：垂直闭环 GA 路线图与硬性验收门禁（v1.0-RC → v1.6）

> [!WARNING]
> **铁律门禁**：上一阶段未能以 100% 真实功能通过全部 Exit Criteria 并获得 `@verifier` 签发 `[approved]` 前，**绝不允许进入下一阶段开发**。

| 阶段与目标版本 | 核心交付清单（垂直打透，零假闭环） | 可实证硬性发布门禁（Exit Criteria） |
| :--- | :--- | :--- |
| **Phase 1A · v1.0-RC**<br>Win 原生安装包 + 5 大主力闭环 + 桥接止损 | 1. 完成 `magpie-core` / `contracts` / `plugin-host` / `pets` 与 **5 大主力客户端**（Claude Code、Codex、DeepSeek Harness、Antigravity、OpenCode）真实扫描、真值折叠、真实投递回写与额度账簿 Rust 移植；<br>2. 完成 Tauri 2 Windows 安装包（NSIS `Setup.exe`/`.msi`/便携 `.zip`）、托盘、自启、`tauri-plugin-updater`、系统原生卸载与 `~/.magpie-agents` 无损迁移；<br>3. 完成 Vite+React+TS Obsidian/Ceramic Cockpit、紧凑顶部 HUD（`bar/notch/orb/dock`）、底部桌宠舞台带（多宠互撞、纸飞机协作）与 `WindowJumpResolver`；<br>4. 完成 [plugins/magpie-hud](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/index.mjs) 本地 `3477` 鉴权反代零降级修复。 | • 在干净无 Node.js 的 Windows 机器上双击 `Setup.exe` 安装 → 开机自启 → 托盘与紧凑舞台无黑框出现 → 系统“应用与功能”干净卸载并可选保留数据；<br>• 对 `magpie-hud/corpus/` 对应样本跑通黄金回归测试；真实探测并回写本机 Claude/Codex/DSH/Antigravity/OpenCode 会话且点击 100% 切回原窗口；<br>• Playwright 视觉评审确认颜值超越 `magpie-hud` 且首页零调试按钮；`magpie-hud` 插件面板在独立端运行时零报错、全功能可用。 |
| **Phase 1B · v1.0-GA**<br>全量 27 扫描器 + 情报雷达 + 跨平台 CI + 外部扩展 | 1. 补齐剩余 22 类本地会话扫描器（达成 27 类扫描 + 105+ Agent 注册表 + WSL 动态同步完整对齐）；<br>2. 移植全量情报雷达（重置共识、AI 日报、免费算力）、`PetPack v1` 透明视频导入与本机 HTTP Pet Control API；<br>3. 上线外部 `stdio JSON-RPC` 进程插件宿主与 `sandbox="allow-scripts"` UI 槽；<br>4. 跑通 GitHub Actions macOS `.dmg` 与 Linux `.AppImage`/`.deb` 构建流水线及 `magpie-hud` 复用 Rust 二进制收敛通道。 | • 107 份 `corpus/` 真实样本全量回归与诚实性门禁 100% 通过；<br>• 外部示例 JSON-RPC 插件（崩溃不影响主程序）与 `PetPack v1` 透明视频包导入实测通过；<br>• Win/macOS/Linux 构建产物完整输出并附带精确签名/公证状态说明。 |
| **Phase 2 · v1.2 GA**<br>Tailscale 多 PC 穿透 + Flutter 原生手机 + 全厂商手环 Tier-1 | 1. 完成 `magpie-mesh`（自动识别 `tailscale.exe` / LAN mDNS / 隧道 + Pinned 自签 TLS 主轨 + `tailscale cert` 可选 + Ed25519 双向同步客户端）；<br>2. 完成 Flutter 原生手机端（Android / iOS，多 PC 聚合、生物识别高危审批、对话回复、Android 前台保活与 iOS 锁屏唤醒策略）；<br>3. 完成 Android 全厂商手环 **Tier-1A（通用高信号摘要）+ Tier-1B（`MessagingStyle` + `RemoteInput` 快捷回复 + `rk >= 2` 熔断）**。 | • 两台不同网络 PC（Tailscale）+ 1 台真机手机完成扫码配对、多机汇总与 `< 300ms` 跨机消卡闭环；<br>• Android 锁屏状态下，真机手环成功收到通知并通过快捷回复完成低危批准、高危命令被物理剥离批准项转向手机确认；<br>• Gradle / Xcode 签名构建通过，iOS 锁屏约束诚实兑现。 |
| **Phase 3 · v1.4 GA**<br>T3 级按需工作台 + 旗舰手环 Tier-2 真机微端 | 1. 完成 `magpie-workbench` 懒加载插件（不碰任何供应商配置）：调用本机 CLI 启动/恢复/中断会话、Git Worktree 并发隔离、隐藏 Git Ref 检查点无损回滚、行级流式 Diff、`portable-pty` + `xterm.js` 远程终端；<br>2. 完成旗舰手环 **Tier-2** 真机通道与独立微应用（小米 Vela `@system.interconnect`、华为 Wear Engine、Apple Watch `WatchConnectivity` + **4 种腕上触觉摩斯波形**）。 | • 未打开工作台时内存增量为 `0`；打开后在真实 Git 仓库完成 Worktree 新建 Agent → 看 Diff → 隐藏 Ref 回滚（`git status`/`git log` 零污染）→ 手机端远程终端交互输入实测；<br>• 至少完成小米 Vela 与华为/Apple Watch 真实协议连通与真机验收记录。 |
| **Phase 4 · v1.6 GA**<br>IM Bot 总线 + 社区插件市场与生态官网 | 1. 完成 `magpie-im` 真传输插件（企微/微信客服真回调 + 公网 Tunnel/Worker 透传方案 + 可选个人号隔离桥、QQ OneBot v11 WS + 官方 Bot、B站直播弹幕 OBS 脱敏剧场 + 实验性私信控台）；<br>2. 完成社区插件 SDK、文档与 `maple-strike` 8 项规范静态官网上线。 | • 企微（经公网入口）、QQ（NapCatQQ/OneBot）、B站直播弹幕分别完成真实环境端到端联调；<br>• 群聊与直播弹幕尝试发审批/命令 100% 在网关层被物理拦截；<br>• 外部示例插件进程崩溃不影响主程序存活。 |

---

## 第 8 章：未来开工时的 Wave 0 门禁与 `/swarm` 并行分工规范

吸取跨角色并行开发极易在契约层返工的教训，正式开工分为 **Wave 0（串行前置门禁）** 与 **Wave 1A（并行攻坚 v1.0-RC）**，严禁未过 Wave 0 直接启动并行编码，且严禁提前铺开 Phase 2–4 的假壳：

### Wave 0：串行前置门禁（冻结契约与底座止损，须先 100% 完成）

1. **归档 v0.1 原型并保留可复用合规资产**：在 `E:\project\maple\magpie-deck` 当前 `HEAD` 建立 `archive/v0.1-prototype` 分支/标签留档，随后在 `main` 清理 v0.1 空壳源码，**完整保留**已对齐 `maple-strike` 规范的可复用资产（`LICENSE`、`CONTRIBUTING.md`、`CONTRIBUTING.zh-CN.md`、`docs/assets/*.jpg`、`.github/` Issue/PR 模板与 `docs/` 静态官网骨架）。
2. **跨仓文档与规则同步**：将本 v2.1 定稿方案同步至 `magpie-deck/docs/`，并同步更新 [magpie-deck/AGENTS.md](file:///e:/project/maple/magpie-deck/AGENTS.md) 与 [THIRD-PARTY-NOTICES.md](file:///e:/project/maple/magpie-deck/THIRD-PARTY-NOTICES.md) 为纯 Rust + Tauri 2 工程规范（清除过时的 Node 22 / 19 个 JS 包描述）。
3. **冻结 `crates/magpie-contracts` 并落地 `magpie-hud` 反代止损**：先冻结全部 HTTP/SSE/IPC/JSON-RPC/Mesh/Wearable 共享类型与诚实性校验规则，并完成 [plugins/magpie-hud](file:///e:/project/maple/magpie-plugin-pack/plugins/magpie-hud/index.mjs) 本地 `3477` 鉴权反代修复且通过 `magpie-plugin-pack` 回归测试。

### Wave 1A：`/swarm` 多智能体并行攻坚（仅限 Phase 1A `v1.0-RC` 独占边界）

| 成员角色 | 负责独占边界 | 核心交付职责 | 独立验收门禁 |
| :--- | :--- | :--- | :--- |
| **`@rust-core`** | `crates/magpie-core/**`, `crates/magpie-plugin-host/**` | SQLite WAL、单调审批栅栏、旧版 `~/.magpie-agents` 迁移、内置 `DeckPlugin` 注册表（严格实现冻结后的 `magpie-contracts`） | `cargo test -p magpie-contracts -p magpie-core -p magpie-plugin-host` |
| **`@rust-agents`** | `crates/magpie-scanners/**`, `crates/magpie-truth/**`, `crates/magpie-delivery/**`, `crates/magpie-usage/**` | 1:1 移植 5 大主力客户端（Claude/Codex/DSH/Antigravity/OpenCode）真实扫描、真值折叠、真实投递回写与额度账本 | 诚实性测试（`mtime` 禁止产出 `phase`）+ `corpus/` 对应样本回归全绿 |
| **`@tauri-shell`** | `apps/desktop-tauri/**` | Tauri 2 壳、NSIS/MSI/便携包打包、Updater、系统托盘、双紧凑透明窗穿透、低冲突热键、Win32 窗口跳转 | `cargo test --release` + 干净无 Node 环境安装/更新/卸载实测 |
| **`@cockpit-ui`** | `apps/cockpit-ui/**` | Vite + React + TS Obsidian/Ceramic 主控台、紧凑四态 HUD、3D 热敏小票 2.0、插件中心 | `npm run build` + Playwright 视觉对比与零调试按钮审查 |
| **`@pet-stage`** | `crates/magpie-pets/**`, `apps/cockpit-ui/src/stage/**` | 底部桌宠舞台带编队状态机、物理碰撞、1D 排斥气泡、纸飞机协作导演 | 双宠碰撞与零重叠自动测试 + 舞台空闲 `0 fps` 验证 |
| **`@verifier`**（独立只读模型） | 全仓库只读审查 | 核对路径/行号、拦截任何假桩/假闭环、重跑全量构建与安装包实测，签发 `[approved]` | 逐项核验 Phase 1A Exit Criteria，任一未闭环直接驳回 |

---

## 第 9 章：核心接口契约与工程附录（Schemas & Checklists）

### 9.1 内置与外部插件通用清单契约（`magpie-plugin.json`）

```json
{
  "schema": "magpie-deck.plugin.v2",
  "id": "community.feishu-notifier",
  "name": { "en": "Feishu Approval Notifier", "zh": "飞书审批通知扩展" },
  "version": "1.0.0",
  "tier": "external-rpc",
  "runtime": {
    "command": "node",
    "args": ["dist/index.mjs"],
    "transport": "stdio-jsonrpc"
  },
  "activationEvents": ["onStartup"],
  "permissions": [
    "sessions:read",
    "approvals:read",
    "pet:stage-control",
    "network:outbound",
    "ui:panel-slot"
  ],
  "allowedHosts": ["open.feishu.cn"],
  "uiSlot": {
    "id": "feishu-config",
    "title": { "en": "Feishu Bot", "zh": "飞书配置" },
    "entry": "ui/panel.html",
    "sandbox": "allow-scripts"
  }
}
```

- **权限最小化与安全护栏**：
  - 外部进程外插件默认无权读取宿主内存或 `~/.magpie-deck/` 密钥文件；
  - `ui:panel-slot` 强制挂载在 `sandbox="allow-scripts"` 且 `connect-src 'none'` 的隔离 iframe 内，单向推送状态快照并仅放行带有真实 `navigator.userActivation.isActive` 且载荷 `<= 64 KB` 的用户主动操作消息。

### 9.2 双紧凑透明窗与 Tauri 原生壳 IPC 契约（`apps/desktop-tauri`）

```ts
// 舞台前端 -> Tauri Rust 壳（顶部紧凑 HUD 窗 + 底部紧凑桌宠舞台带共用协议）
export type StageToTauriMsg =
  | { cmd: "stage_ready"; monitorId: string; windowRole: "hud" | "pet-strip" }
  | {
      cmd: "update_hit_rects";
      monitorId: string;
      windowRole: "hud" | "pet-strip";
      rects: Array<{ id: string; x: number; y: number; w: number; h: number; interactive: boolean }>;
    }
  | { cmd: "resize_pet_strip"; monitorId: string; heightPx: number; expandedForDrag: boolean }
  | { cmd: "request_focus_for_input"; reason: "reply-box" | "search" }
  | { cmd: "restore_previous_foreground" }
  | { cmd: "jump_to_session"; sessionId: string; client: string; projectPath: string; pid?: number }
  | { cmd: "set_click_through_lock"; locked: boolean }
  | { cmd: "set_hide_from_capture"; hidden: boolean };

// Tauri Rust 壳 -> 舞台前端
export type TauriToStageMsg =
  | { evt: "hotkey_decision"; slot: number; action: "allow-once" | "deny" | "allow-always" } // 默认绑定 Ctrl+Alt+Shift+1..9 或 Alt+Shift+M 后 1..9
  | { evt: "focus_shield_state"; active: boolean; reason: "fullscreen" | "typing-burst" | "none" }
  | { evt: "cursor_hover_state"; hoveredRectId: string | null; modifierUnlockHeld: boolean }
  | { evt: "foreground_screen_luma"; avgLuma: number };
```

### 9.3 开放桌宠资产包（`PetPack v1`）与本机 Pet Control API

1. **目录与清单约定**（兼容静态 SVG Rig/Lottie 与 `VP9-Alpha .webm` / `HEVC .mov` 透明视频）：

```json
{
  "schema": "magpie-deck.petpack.v1",
  "id": "pip-cyber-magpie",
  "name": { "en": "Pip (Cyber Magpie)", "zh": "小鹊 · 赛博灵鹊" },
  "author": "鸿枫 / hongmaple",
  "license": "SEE LICENSE IN LICENSE",
  "renderer": "svg-rig",
  "videoAssets": {
    "webmAlpha": "assets/webm/",
    "movHevc": "assets/mov/"
  },
  "metrics": {
    "baseWidth": 96,
    "baseHeight": 96,
    "groundOffsetY": 6,
    "bubbleAnchorY": -14,
    "hitboxPolygon": [[16, 12], [80, 12], [84, 88], [12, 88]]
  },
  "vocab": {
    "idle": ["breath", "blink", "look-around"],
    "working": ["type-fast", "read-scroll", "search-lens"],
    "waiting": ["jump-alert", "hold-sign"],
    "collaborate": ["fold-paper-plane", "catch-plane", "high-five"],
    "happy": ["spin-cheer", "sparkle"],
    "sleep": ["curl-nap", "snore-z"]
  }
}
```

2. **本机开放 Pet Control HTTP API（供外部插件/脚本把桌宠当实体嘴替）**：
   - `GET /api/pets/state`（只读获取场上各宠物位置、当前状态与气泡文本，受 Bearer Token 或本地白名单校验）
   - `POST /api/pets/say`（请求指定宠物展示口语化气泡与表情，受防刷屏冷却队列约束）
   - `POST /api/pets/emote`（触发指定动作包，如庆祝、举牌、睡觉）

### 9.4 `magpie-hud` 10 个 MCP 工具无损双栖代理矩阵

| MCP 工具名 | 独立端未运行（插件自治模式） | 独立端已运行（`daemon.lock` 薄桥接模式） | 向后兼容约束 |
| :--- | :--- | :--- | :--- |
| `list_sessions` | 插件本地扫描 27 类客户端返回 | 代理至 `magpie-deck` 返回聚合本机+远端对等节点会话 | 保留全部既有必填字段，附加 `environmentId`/`hostLabel` |
| `send_message` | 插件直接投递至 Claude/Codex/CLI 队列 | 经 `magpie-deck` 统一队列投递并同步触发桌宠纸飞机动画 | 返回 `{ id, state }` 结构 100% 不变 |
| `start_session` | 插件调用本机 CLI 启动会话 | 经 `magpie-deck` 严格遵守双零干涉规则启动 | 返回结构与拒绝错误码不变 |
| `get_message` | 读取本地消息账本 | 读取 `magpie-deck` 统一账本 | 完全一致 |
| `list_quotas` / `get_usage_summary` | 插件本地读取 `quotas.json` & `usage.jsonl` | 代理至 `magpie-deck` Rust 账本（可选含多机汇总） | 保留 `unpriced` / `cost: null` 诚实口径 |
| `update_hud_settings` | 写入 `~/.magpie-agents/hud-settings.json` | 写入 `magpie-deck` 并实时驱动桌面 HUD 与多桌宠舞台 | 字段语义 100% 兼容 |
| `get_reset_radar` / `get_ai_briefing` / `get_free_token_deals` | 插件本地情报源缓存 | 代理至 `magpie-deck` 情报引擎 | 返回格式完全兼容 |
| **宿主嵌入页（`page/` 侧栏与面板）** | 由插件内嵌页服务渲染 | **由插件 `3477` 本地 `pageservice` 鉴权反代呈现 `magpie-deckd` 同款视图（绝不传 `engine=null`，严格遵守 `connect-src 'none'`、`Origin: null` 与 `#focus=`）** | 彻底消除面板降级报错与 CSP 拦截 |

---

*Copyright (c) 2026 鸿枫 (hongmaple). Released under Community License v1.0 (`maple-strike` 开源规范).*
