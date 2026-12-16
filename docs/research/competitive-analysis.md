# MapleOS 竞品深度拆解与目标产品现状取证报告

> **研究对象**：目标产品 `magpie-deck`（v2.0.0，计划重构演进为 **MapleOS**）与 5 个核心参考项目（`magpie-hud`、`agent-hud-open`、`dsh-pet`、`Coopanion`、`orca`）  
> **作者**：鸿枫 (hongmaple) · **合规声明**：本文仅做只读源码审计、实机运行时取证与黑盒架构研究；严禁复制或引入任何 `AGPL-3.0`（`Coopanion`）或非商业素材（`dsh-pet`「大肥鱼」`CC BY-NC-SA 4.0` 视觉与提示词）进入代码目录。

---

## 1. 证据等级体系与运行时可行性清单

本次研究采用严格的 7 级证据标准，所有关键结论均绑定确凿源码路径、行号或实测运行证据；**未在当前环境跑通的项目绝不伪称已运行验证**：

| 证据等级 | 定义 | 适用范围 |
| :---: | :--- | :--- |
| **L1** | **已实现，并通过源码与实机运行验证** | `magpie-hud`（沙盒实启 + `263` 单测 + `check` 门禁）；`magpie-deck`（Rust `40/40` + Windows MSI 实机截图） |
| **L2** | **已实现，通过源码确认（受限于依赖/子模块/平台未本机全跑）** | `agent-hud-open`、`dsh-pet`、`Coopanion`、`orca` 核心实现模块 |
| **L3** | **部分实现（骨架/单端存在，端到端未闭环）** | `magpie-deck` 的 `magpie-im`、Tier-2 穿戴桥、`mobile-flutter`、`launcher.rs` |
| **L4** | **仅 UI 展示、静态配置或装饰动画** | `magpie-deck` 的纸飞机协作、Orca 实验性编排 UI（已暂下线） |
| **L5** | **规划中或仅文档描述（代码尚未落地或被门控屏蔽）** | `magpie-deck` 蓝图、`agent-hud-open` README 里的闭源 iCloud/iPhone Remote |
| **L6** | **未发现（全仓零实现）** | `Coopanion` 的 MCP/Skill/Project/Task；`magpie-deck` 的 `Project`/DAG/Orchestrator |
| **L7** | **因环境/闭源/子模块限制无法运行验证** | 见下表各仓库实际运行边界 |

### 1.1 六大仓库资产与运行可行性实录

| 项目与路径 | 许可证 | 资产规模（忽略构建缓存与 `node_modules`） | 本机 Windows 运行/检查实录 | 证据上限与阻塞原因 |
| :--- | :--- | :--- | :--- | :--- |
| **目标产品 `magpie-deck`** (`E:\project\maple\magpie-deck`) | Community License v1.0 | 14 Rust Crates + `apps/cockpit-ui` + `apps/mobile-flutter` + `apps/wear-{vela,harmony,watchos}` + `packages/plugin-sdk` + `deploy/im-relay` | **已实启**：Windows MSI 安装后在用户实机桌面打开（见截图），Rust `40` tests + Playwright `PLAYWRIGHT_E2E_ALL_PASSED=1` + Flutter `analyze`/`test`/`assembleRelease` 全通过 | **L1**（Windows 核心）；Tier-2 穿戴 AAR 与 macOS/iOS 仍受限于宿主条件（L7） |
| **HUD 参考 A `magpie-hud`** (`E:\project\maple\magpie-plugin-pack\plugins\magpie-hud`) | 开源随包 | ~301 文件：`lib/`（~11.8k LOC ESM）、`webapp/`（~9.5k LOC 原生 ESM+CSS）、`desktop-rust/`（~2.6k LOC `tao+wry`）、`dsh/`、`corpus/` | **已安全沙盒实启**：`MAGPIE_AGENTS_HOME=$env:TEMP\...` 启动 `tools/dev/hud.mjs --port 3493 --no-hud`，`/api/hud-snapshot` 返回 `AGENTS=108 HUD_MODE=bar ACTIVE_ONLY=True`，`hud.html`/`pet.html`/`app.html` 均返回 `200`；此前全量 `263/263` 单测 + `npm run check` 通过 | **L1** |
| **HUD 参考 B `agent-hud-open`** (`E:\project\maple\tmp\agent-hud-open`) | Apache-2.0 | 1,437 文件（~203k LOC）：11 Rust Crates（~141k LOC）+ 3 Apps & 6 TS 包（~61k LOC）+ `.github/workflows/windows.yml` | **未直接启动**：检查 `node src/tooling/build.mjs --platform windows --print-plan` 成功；本机无 `node_modules/` 与 `target/`，未编译；闭源 `ProductExtension`（iPhone/Watch/iCloud Remote）不在开源仓库 | **L2**（开源桌面源码）；**L7**（闭源 `ProductExtension` 与 macOS `TaoNonactivatingPanel`） |
| **桌面宠物参考 `dsh-pet`** (`E:\project\maple\tmp\dsh-pet`) | 代码 MIT；「大肥鱼」形象 `CC BY-NC-SA 4.0` | ~520 TS/JS/Py/Swift 文件 + `openapi.yaml`（3,802L，61 API）+ 115 个 `640×360` VP9-Alpha `.webm`（55.54 MB）+ 3 套提示词配方 | **未编译启动**：本机已有 `~/.dsh/electron/electron.exe`（225.4 MB），但仓内 `node_modules/` 与 `lib/`、`shared-core.js` 未构建，`.tools/ffmpeg.exe` 与原始 `.mp4` 源视频不在仓内；`site/index.html` 为指标看板而非宠物预览 | **L2**（完整源码与 OpenAPI 契约）；**L7**（需 `pnpm install && pnpm run build` 方可脱机预览） |
| **Bot 参考 `Coopanion`** (`E:\project\maple\tmp\Coopanion`) | **AGPL-3.0-or-later**（强传染隔离红线） | 1,698 跟踪文件：`core/`（107）、`app/`（34）、`console/`（379）、`packages/`（956）、`installer/`（7）、`tests/`（89）、`telemetry-server/` | **未运行**：`vendor/cortico` 子模块为空目录、`node_modules/` 与 `build/` 不存在；纯只读静态剖析 | **L2**（全部源码）；**L7**（子模块未初始化且严禁运行/引用其代码） |
| **多 Agent 工作站参考 `orca`** (`E:\project\maple\tmp\orca`) | MIT | 超大型工程：788 个编排源码文件、660 个 Bot 文件、1,401 个 `native-chat` 文件、4,989 个单测 + 127 个 Playwright E2E + 18 个多语言 `native/` 模块 + `cloud/` + `mobile/` | **未构建启动**：`node_modules/` 与 `out/` 不存在；已深入读完编排 DB Schema、DAG 收敛、UI Shell、E2EE v2、Relay/CF Edge、Bot/Automation、Skills/MCP/Plugin v2 源码 | **L2**（完整前后端/Cloud/Native 源码）；**L7**（未在本地安装运行） |

---

## 2. 目标产品（`magpie-deck`）实机截图与源码级病灶深挖

用户安装最新构建的 `Magpie Deck_2.0.0_x64_en-US.msi` 并在 Windows 11 实机启动后截图（`media_1796874972295_0416fbb4.jpg`），直观暴露出 **6 项直接摧毁产品体验的硬伤**，全部可在源码中定位到精确行号：

### 2.1 实机截图 6 大故障精确归因（L1 取证）

1. **顶部 `Magpie HUD` 与底部 `Magpie Pet Stage` 出现实色白/浅蓝 Win32 标题栏，遮挡并截断主界面（L6 窗口致命缺陷）**：
   - `apps/desktop-tauri/tauri.conf.json:27-55` 将 `"hud"` 与 `"pet-strip"` 配置为 `"transparent": true, "decorations": false, "visible": false`。
   - **底层机理（对比 `magpie-hud/desktop-rust/src/platform.rs:241-244`）**：`tao 0.38.0`（`window_state.rs:241`）即便设置 `decorations: false` 仍默认写入 `WS_CAPTION | WS_SYSMENU` 和 `WS_EX_WINDOWEDGE | WS_EX_APPWINDOW`。
   - `apps/desktop-tauri/src/lib.rs:659-670` 先调用 `apply_transparent_chrome(&hud)` 在 Win32 层面清掉 `WS_CAPTION`、加上 `WS_POPUP | WS_EX_TOOLWINDOW`，紧接着又调用 `position_hud_window` / `position_pet_strip_window`（内部调用 `tao` 的 `set_position`/`set_size`）以及 `hud.show()` / `strip.show()`。`tao` 在 `VISIBLE: false -> true` 状态迁移中触发 `WindowFlags::apply_diff()`（`tao/window_state.rs:412-432`），**直接用 `SetWindowLongW` 把 `apply_transparent_chrome` 的样式全部覆盖回滚，重新写回 `WS_CAPTION | WS_SYSMENU` 标题栏**。
   - 同时 `apps/desktop-tauri/src/win32_chrome.rs:139` 声明了 `WS_EX_NOREDIRECTIONBITMAP` 却将其留作 dead code 未使用，`set_click_through()`（`win32_chrome.rs:210-216`）又每 `120ms` 写入 `WS_EX_LAYERED` 却未配合 `SetLayeredWindowAttributes` 或无重定向位图，导致 Windows DWM 画出巨大的白/浅蓝不透明窗口标题条，直接横劈主控台底部与桌面顶部。
2. **顶部 HUD 显示原始冷数字 `0/388 Agents Deck`，而非聚焦活跃工作态（L6 UX 退化）**：
   - 契约 `crates/magpie-contracts/src/settings.rs:319` 定义了 `hud_show_only_active: true`，但 **`apps/cockpit-ui/src/views/HudView.tsx:97-98, 161-177` 完全忽略了 `hudShowOnlyActive`、`opacity` 与 `hudMaxEngines`**。
   - `magpie-core/src/server.rs:1231` 将磁盘扫出的 388 条全量历史/沉睡会话打包成 `"total": sessions.len()`，导致在 0 个活跃任务时 HUD 仍高亮显示无意义且刺眼的 `0/388 Agents`。
3. **底部 6 只桌宠几乎一模一样且出现重复标签「羽伴」（L6 视觉与数据映射缺陷）**：
   - **标签重复**：`crates/magpie-pets/src/lib.rs:53-63` 的 `companion_meta()` 仅硬编码了 5 个客户端（`claude`、`codex`、`dsh`、`antigravity`、`opencode`），第 61 行对其余 20+ 客户端一律兜底成相同的 `"羽伴"` 与灰蓝色 `#94a3b8`；且 `sync_from_state()`（`L165-181`）在无活跃会话时强行从 388 条历史文件按客户端补齐 6 只宠，于是第 5、第 6 只同时变成 `"羽伴"`。
   - **外形雷同且僵死**：`apps/cockpit-ui/src/stage/PetSvg.tsx:160-206` 所有鸟类共用了同一套深藏青渐变身体轮廓（仅翅膀/领巾有 `1.6px` 描边色差异）；服务端 `PetDirector::tick_physics()`（`magpie-pets/src/lib.rs:281-313`）与 `maybe_social_encounter()`（`L374-394`）在 `magpie-core` 中**零调用方**（死代码）；前端空闲时 `pet.css:82-86` 的 `.stage-idle` 又用 `animation: none !important` 彻底锁死帧动画，6 只宠在窗口中如同 6 个静态贴图。
4. **主控台左下角侧栏空间挤压重叠（L6 CSS 布局缺陷）**：
   - `apps/cockpit-ui/src/styles/app.css:4, 88-111` 固定侧栏宽 `224px`（内框净宽仅 `180px`），`CockpitApp.tsx:341-344` 将长主机名 `DESKTOP-D5NK6M...` 与「当前节点」塞进未设 `min-width: 0; overflow: hidden; text-overflow: ellipsis` 的 `.host-row`，导致文本挤压变形，且整个 `.cockpit-sidebar` 缺乏垂直滚动容器，与底部 `pet-strip` 碰撞。
5. **交互架构停留在“8 标签 CRUD 后台”，缺乏工作站中心性（L3/L7 产品断层）**：
   - `CockpitApp.tsx:34, 292-301` 平铺 8 个权重相等的管理后台 Tab（`总览 / 会话与投递 388 / 用量与小票 / 桌宠衣橱 / 跨端网格 / IM / 插件 / 设置`），点击「会话与投递」把 388 张历史卡片无搜索、无分组直接全量平铺在 DOM 中，甚至把真正能干活的 T3 Workbench 埋在 388 张卡片的最底端（`L645-651`）。
6. **核心真核以外多处子系统存在“假闭环 / 未接线 / 契约失配”（L3/L4/L6）**：
   - `apps/desktop-tauri/src/lib.rs:543-560` 的 `try_attach_existing_daemon()` 读取锁字段 `"port"`（实际 `bridge.rs:28` 写入的是 `"httpPort"`）且请求不存在的 `GET /api/health`；
   - `magpie-core/src/storage.rs:99-112` 的 `usage_ledger` SQLite 表 **0 次被读写**；`sessions` 表只写不读；`usage_active`/`pets_active` 开关（`server.rs:549-550`）从不生效；
   - `magpie-workbench/src/launcher.rs:101-131` 用 `Stdio::null()` 启动 CLI 并立即丢弃 `Child` 句柄，完全无法监管进程输出与退出码；
   - `magpie-im` 的 `push_wecom_message`、`build_wecom_template_card`、`run_qq_official_ws`、`poll_bilibili_dm_sessions` 均无运行时调用方；
   - `magpie-mesh` 的 `MeshRouteType::Mdns`（`discovery.rs:150-159`）实为 UDP 路由 IP 探测，并非真实 mDNS；跨端同步的 `quotas` 长期写死为空 `{}`（`server.rs:190`）；移动端 `MeshClient`（`mesh_client.dart:36-62`）不持久化密钥和已配对主机，重启即失忆；Android Vela/Huawei 桥（`VelaInterconnectBridge.kt:61-72`、`WearEngineBridge.kt:58-69`）仅为未接真实 SDK 的反射空桩；
   - `magpie-truth/tests/truth_corpus_parity.rs:92` 硬编码了本机绝对路径 `e:\project\maple\magpie-plugin-pack\...`。

---

## 3. 五大参考项目深度源码拆解与对比

### 3.1 HUD 参考 A（`magpie-hud`）vs HUD 参考 B（`agent-hud-open`）横向对标

| 对比维度 | HUD 参考 A：`magpie-hud`（鹊楼 v0.3.4） | HUD 参考 B：`agent-hud-open`（Tauri 2 重构版） | MapleOS 融合决策 |
| :--- | :--- | :--- | :--- |
| **Win32 无边框透明实现** | **5 层硬核防御**（`desktop-rust/src/platform.rs:51-215`）：创建时 `.with_no_redirection_bitmap(true)` + `.with_undecorated_shadow(false)`；`win_chrome::apply` 清除 `WS_CAPTION/WS_EX_APPWINDOW` 并加 `DWMWA_WINDOW_CORNER_PREFERENCE=DONOTROUND`、`DWMWA_BORDER_COLOR=NONE`；绕开 `tao::set_visible` 改用同步 Win32 `ShowWindow(SW_SHOWNOACTIVATE)`；每 tick O(1) `ensure()` 守护；`double-rAF` 首帧完成才现身；内置 `--selftest-chrome` | Windows 使用通用 Tauri WebView2 透明窗（`hud/configure.rs:107-124`），未走深度 DWM 擦除，`docs/platform-builds.md:94-95` 坦言 Windows 实机验收尚未彻底完成；macOS 维护定制 `tao` fork (`TaoNonactivatingPanel`) 实现全屏之上不抢焦点 | **直接采用 `magpie-hud` 的 5 层 Win32 方案**重写 `magpie-deck` 窗口底座（从 `create -> ready -> ShowWindow(SW_SHOWNOACTIVATE)` 彻底杜绝白条） |
| **形态与屏幕适应** | **4 种成熟形态**：`bar`（顶部/底部自适应药丸）、`notch`（刘海双翼）、`dock`（左右磁吸 `76-84px` 竖条，拖拽自动变形）、`orb`（星环浮标）；3 档屏幕预算（`adaptive.mjs:9-37`）；`measureBarNaturalWidth()` 令透明窗紧密贴合内容 | **2 种形态**：`notch`（SVG 贝塞尔凹肩 + WebGPU 边框无缝贴合，空闲保持 `#000`）与 `simple`（支持 `rings/segments/bars/numbers` 4 风格，`AgentMark` 工作时变身为动态追踪光标的小机器人 `BotMark`）；无 `dock` 与 `orb` | 保留 **4 形态矩阵**，吸收 `agent-hud-open` 的 **`AgentMark -> BotMark` 工作态变形** 与 **`DockEnds`（`head`/`tail` 胶囊收容）** |
| **屏幕流光与提示交互** | 纯 CSS 旋转遮罩光环（`hud.css:324-337`）；缺统一外围流光；内置音频合成（`sound.mjs` 5 音色）与通知中心去重 | **WebGPU WGSL SDF 流光**（`glow-rim-shader.ts` 6 风格 × 6 动效，工作 3s / 空闲 7s，零帧开销静呼吸 + `StaticRim` 自动降级）；新消息先于芯片旁弹出 `3s/5s` 后自动飞入左右 `DockEnds` 并带 `FadeRing` 倒计时衰减；纸飞机 `FlightLayer` 跨会话传话可视化 | 吸收 **屏幕/岛边缘轻量流光（带零开销/Canvas 降级）** + **`DockEnds` 收容机制** + **真正由编排消息驱动的 `FlightLayer` 纸飞机**，同时保留 `magpie-hud` 的多音色提示 |
| **状态过滤与诚实规则** | `resolveHudEngines`（`engine-bar.mjs:20-192`）Strict 6 态优先（`waiting > working > done(<3m) > online > idle > offline`），默认仅展示活跃节点；真值引擎 `source.kind` + 闭集 `unknown.reason`，`eval-waiting` 精确率/召回率 **100%**，`27/27` 变异测试全杀 | 33 个纯数据描述符（`agents/src/agent.rs:44-107`）+ `PerOs<Support<T>>` 显式能力矩阵 + 111 模型 integer `i128` 精算计费；**但** `session_state.rs` 对部分 DB 会话默认落 `idle` 且静默丢弃脏记录（`parity/README.md:77`），无 `fenceToken` 与高危熔断 | **严守 `magpie-hud` / `magpie-contracts` 的诚实性红线**，借鉴 `agent-hud-open` 的 `PerOs<Support<T>>` 能力声明矩阵 |
| **AI 自定义 HUD / 零干涉** | 无 AI 编排 HUD DSL；**严格遵守零干涉**（不读第三方应用 Cookie，不托管用户 API Key） | 支持 MCP `draft_hud` 12 原语声明式组合面板（带 2 分钟 `Save/Discard` 预览条与脱敏截图验证），**但**越界读取应用 Cookie 与内置 Web 登录管理 Key（违反 MapleOS 红线） | 可选吸收 **AI 只读视图布局卡片声明式 DSL**，但**坚决禁止读取任何外部 Cookie 或托管 API Key** |
| **多屏与资源开销** | `GetMonitorInfoW` 原生识别多屏工作区与负坐标、125%/150% DPI 缩放；Rust 壳仅 `939 KB`，全量 RSS 增量极低 | `QueryDisplayConfig` 物理设备路径持久屏幕 ID、per-screen 独立的 `HudWindows`、Chrome-style 高级 Subagent Gantt 图；但 M1 Max 空闲约 `240MB + 70~170MB/屏` | 引入 `QueryDisplayConfig` 持久屏幕 ID 与 Subagent Gantt 时间线，维持单主窗 + 紧凑悬浮窗极低内存基线 |

### 3.2 桌面宠物参考 `dsh-pet` 核心机制拆解

- **做对了什么（L2）**：
  1. **三件套稳定透明资产管线**：Frame-0 闭环绿幕提示词配方 → 去水印 + `libvpx-vp9` `yuva420p` Alpha 抠像 → 首尾帧身高校准归一化 (`FEET_Y`) → `640×360@24fps` 轻量封装 + macOS `AVAssetWriter` HEVC-with-Alpha（`scripts/*.py`, `scripts/hevc_alpha_encoder.swift`），确保跨动作切换脚底坐标绝对对齐不漂移。
  2. **零大模型成本的确定性工具转译器（`src/host/tool-detail/copy.ts:26-180`）**：将 `edit`/`grep`/`git push` 等 14 类工具与 32 条 Shell 命令映射为拟人化短口播，过滤含密参数、`5000ms` 状态防抖、`1500ms` 完工沉降验证（确认无阻塞子 Agent 再报喜）。
  3. **跨平台物理手感与多屏 DPI 校准**：过阻尼弹簧拖拽（`K=200, C=30`）、150ms 尾迹速度估算 + 双击弹弓（`SUBSTEP_PX=8` 防穿模）、精确多屏矩形并集边界（消除 L 型死区）与 `--force-device-scale-factor=1` 跨屏 DPI 线性化。
  4. **可被第三方调用的控制面与排他锁**：`openapi.yaml` 定义 61 个控制端点、TTL 排他编排锁（`lockId` + 用户点击即时抢占）与生命周期回执（`accepted -> playing -> ended`）。
- **绝对不能照搬的问题（L2/L6）**：
  1. **每只宠开 1 个 Electron `BrowserWindow` + Win32 禁用硬件加速**：每宠独占 70–130 MB 内存与全 CPU 软解 VP9-Alpha，5 只宠即吃掉 400–700 MB 内存 + 持续解码发热；`main.js` 且缺失 OS 级全屏游戏/用户离开（`GetLastInputInfo`）停帧退让。
  2. **无 Agent 身份绑定**：全部宠物被动映射同一全局最高优先级的单一会话，彼此间仅有物理碰撞，没有任何“工作编队分工”语义，也缺乏直接内嵌审批按钮的处置能力。
  3. **IP 合规**：`大肥鱼` 形象与提示词为 `CC BY-NC-SA 4.0`，MapleOS 绝不直接搬用。

### 3.3 Bot 参考 `Coopanion` 核心机制拆解（AGPL-3.0 洁净室观察）

- **做对了什么（黑盒设计理念 L3/L5）**：
  1. **环境拟人化智能协作体定位**：验证了「桌宠/伴侣 + 记忆 + 定时唤醒 + OS 执行」远强于单纯聊天框——通过 `CONSTITUTION.md` + `PARTNER.md` + 每次文件写操作自动 `git commit` 的透明可审计 Markdown 记忆体系、5 级优先级 `WakeBus`（`interrupt` / `preempt` / `flush` / `debounce` / `piggyback`）、DST 安全的 `alarms.json` 自主定时闹钟、应用设置变更与版本更新感知流（`NoticeWorld`），实现了“持续在场”的助手感。
  2. **流式工具执行可视化与以人为先退让（`pet-status.ts`, `cua.ts`）**：流式解析尚在吐字中的工具 JSON 参数实时报出具体工作内容并脱敏敏感参数；OS 级自动化遇到人类键鼠微动（`GetLastInputInfo` / 游标位移 >2px）哪怕打字到一半也立刻礼貌让权，并设独立的终端/`Win+R` 二次确认闸。
  3. **工程韧性细节**：Host 掌握的 `1500ms` 鼠标穿透租约与 Windows **免全局钩子 15ms 游标轮询**（防高回报率游戏鼠标卡顿）；Windows 事务性可回滚 NSIS 升级；不透明源 CSP 沙箱化装扮包 iframe。
- **严重问题与不能照搬的架构（L3/L5）**：
  1. **AGPL-3.0 传染性**：代码绝对不可抄袭或引入。
  2. **无结构化多 Agent/Task/Project 模型**：单进程只能跑 1 个 Bot，所有任务退化成非结构化 `todo.md` 文本，0 MCP、0 Skill、0 子 Agent 编排、0 内置 IM 通道（聊天通道全依赖不设沙箱直接在 Core 进程执行的 npm 包）。
  3. **跨通道隔离仅靠 Prompt（危险）** + **接管 LLM 供应商 Key**：不符合 MapleOS 的硬件/通道级机械熔断与双零干涉原则。

### 3.4 多 Agent 工作站核心参考 `orca`（v1.4.214）深度拆解（L2/L4）

`orca` 之所以让人感到“它是一个完整工作站而不是几个拼在一起的窗口”，源于它把 **Workspace/Project、Agent Runtime、Task DAG、Bot、Device** 用严谨的数据模型和交互结构彻底打通：

- **A. 多 Agent 与会话管理（`src/main/native-chat/`, `agent-launch/`, `ai-vault/`）**：
  - 区分 **Worktree/文件夹工作区** 与 **会话（Terminal PTY 或 Structured Chat UI）**；通过自研 Rust `native/orca-terminal-host`（带 Job Object 与跨崩溃 `PrepareHandover` 热接管）和结构化对话日志适配器支持 **30+ CLI Agent**，允许用户在同一个面板里在 **Structured Chat（带 diff 批注、检查点回滚）↔ Raw Terminal** 之间无缝切换；`AI Vault` 统一扫描跨工具全量会话提供全局全文检索与恢复。
- **B. 项目管理（`src/main/project-groups/`, `workspaces/`, `github/`, `linear/`, `jira/`）**：
  - 显式支持 **Git Worktree 并发工作区、普通文件夹工作区（不强求 Git）以及多仓库 Project Group**；侧栏按 Project 聚合工作区、链接 PR 状态与 Issue 看板；内置嵌入式 Chromium 浏览器（支持手机/桌面视口切换与 Design Mode）及 iOS/Android 模拟器联动。
- **C. 多 Agent 真实编排机制（`src/main/runtime/orchestration/`, `create-core-tables-sql.ts`, `create-graph-tables-sql.ts`）**：
  - **真核实证**：Orca 绝非 UI 摆设！它在 SQLite WAL 中落地了完整的 **`Run`（命名空间+收件箱）→ `Task`（`spec` + `deps` JSON DAG + 6 种状态 `pending|ready|dispatched|completed|failed|blocked`）→ `Dispatch`（执行实例/终端绑定/生命周期 `starting..succeeded/abandoned`）→ `Message`（9 类信件 + FIFO `deliveries` 栅栏确认）→ `Decision Gate`（阻塞门控问题）**，支持最长深度 4 层嵌套子 Worker 与跨机 `--on <server>` 联邦调度！
  - **诚实短板**：文档（`cli/orchestration.mdx:12-15`）明确标记其为 **Experimental**，当前主要靠 CLI (`orca orchestration ...`) 驱动，**其实验性编排 UI 面板正处于下线不可用状态**。
- **D. 多设备架构（`mobile/`, `cloud/`, `src/main/mobile-desktop-relay/`, `src/shared/execution-host/`）**：
  - **清晰区分执行宿主与展示端**：`HostAuthority` 严格定义 **本地桌面 / SSH Managed Server / 常驻无头 `orcad` Server / BYO Cloud VM** 四类执行宿主，Mobile（Expo RN + 宿主下发 SHA 校验 Web Bundle）和 Web（`vite.web.config.ts` 直接复用同一 `src/renderer`）始终是轻量控制面。
  - **工业级连接**：基于 X25519 + HKDF-SHA256 E2EE v2 + Ed25519 设备证明，支持 LAN 直连 ↔ Cloud Relay（GCP Run / Cloudflare Workers Durable Objects 9 态拼接机）无感升降级、`ORCA_LAYOUT_OWNER=main` 服务端单一写者布局流同步，以及独立的 APNs/FCM 推送网关（256 条序号防重与撤销同步）。
- **E. Bot、自动化与生态（`src/main/bots/`, `automations/`, `plugins/`, `skills/`, `mcp-servers/`）**：
  - Bot 是隐藏项目组下自带独立目录（`SOUL.md` + `MEMORY.md`）的常驻数字队友，能发起定时 Cron/RRULE 自动化（带 `--precheck` 预检、凌晨记忆自整理、工作日只读巡检“Look around”），接入 Slack/GitHub/Linear/Discord/Google/Webhooks，并在需要写代码时直接派发 Orchestration DAG Worker；
  - 统一管理 11 种 Agent 的 MCP 配置并用 `stdio-bridge` 代理远端 HTTP MCP 令牌（不向 Agent 暴露明文密钥）；用 4 级权限隔离的 **Plugin System v2**（Zero-network `<webview>` + Sucrase TSX Worker）替代不安全的任意节点执行。
- **Orca 的主要短板（正是 MapleOS 的超车窗口）**：
  1. **零桌面环境存在感**：`HUD = 2.0`、`Desktop Pet = 2.0`，没有真正的常驻悬浮 HUD（只有普通原生窗体和顶栏状态点），宠物仅为实验性窗口内 DOM 贴片；
  2. **无本地穿戴直连 & 本土 IM 弱**：无 Watch/百元手环快捷审批与高危物理熔断，缺少企业微信/QQ OneBot/B站生态；
  3. **多 Agent 编排缺少可视化控制室**：强 CLI 驱动，缺少人类直观审阅 DAG 拓扑与审批流的控制面，且默认 Bot 权限偏宽（`full-access`）；
  4. **Electron + 多子系统极重**：维护成本与内存极高（18 个原生子模块、数十条静态棘轮脚本），且未内置严格的数据真值诚实门禁。

---

## 4. 16 维度竞品量化评分矩阵（0–5 分制，附证据索引）

> 分值定义：`0` 未发现能力；`1` 基础/概念展示；`2` 部分实现；`3` 基本完整；`4` 成熟完善；`5` 完整可靠且具备明显竞争优势。

| 评估维度 | `magpie-hud` | `agent-hud-open` | `dsh-pet` | `Coopanion` | `orca` | `magpie-deck` (当前 v2.0) | 关键取证依据摘要 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **1. 产品定位** | 4.5 | 4.5 | 3.5 | 4.0 | **5.0** | **2.5** | Orca 清晰定位于并行 Agent IDE/工作站；`magpie-deck` 在被动仪表盘/T3 控制台/桌宠间摇摆 |
| **2. UI / UX** | 4.5 | 4.5 | 4.0 | 4.5 | **4.5** | **1.5** | `magpie-deck` 实机出现白/蓝标题栏遮挡、388 条未分页卡片、侧栏重叠（`HudView.tsx`, `CockpitApp.tsx`） |
| **3. HUD 能力** | **4.8** | **5.0** | 1.5 | 2.0 | 2.0 | **1.5** | `magpie-hud`（4 态 + 5 层 Win11 无边框 + 磁吸）与 `agent-hud-open`（WebGPU 流光 + `DockEnds`）领先两代 |
| **4. 桌面宠物** | 3.5 | 2.5 | **4.5** | **5.0** | 2.0 | **1.0** | `dsh-pet` 与 `Coopanion` 具高活手感/语音/物理；`magpie-deck` 6 只相同暗鸟、重复「羽伴」、物理未接线 |
| **5. Bot 能力** | 0.5 | 0.0 | 2.5 | 4.0 | **4.5** | **1.5** | Orca（`SOUL.md`/`MEMORY.md`+群聊+定时+连接器）与 Coopanion 均成体；`magpie-deck` 仅 4 动词审批中继 |
| **6. Agent 管理** | 3.5 | 4.5 | 1.5 | 1.5 | **5.0** | **2.0** | `magpie-deck` 仅有静态目录扫描+`Stdio::null()` 孤儿启动（`launcher.rs:101`），缺 `Definition/Instance` 生命周期 |
| **7. 会话管理** | 3.5 | 4.5 | 1.5 | 3.0 | **4.5** | **2.0** | `magpie-deck` 虽有真值折叠（`magpie-truth` L1），但无搜索、归档、富对话回放与工作区协同 |
| **8. 项目管理** | 1.0 | 2.5 | 0.5 | 1.5 | **4.5** | **1.0** | `magpie-deck` 无 `Project` 实体/表，仅靠 `WorkbenchPanel` 手填 repo 路径调 Git Worktree |
| **9. 多设备** | 1.0 | 2.0 | 1.0 | 0.5 | **5.0** | **2.0** | `magpie-deck` 有真 TLS+Ed25519 WSS（`magpie-mesh`），但缺离线队列、历史/项目同步、假 mDNS、移动端重启丢密钥 |
| **10. 多 Agent 协作** | 2.0 | 4.5 | 1.0 | 1.0 | **4.0** | **0.5** | Orca 有真实 SQLite Run/Task DAG/Dispatch/Mailbox；`magpie-deck` 纸飞机纯属视觉动画 |
| **11. 消息和通知** | 3.5 | 3.0 | 3.0 | 4.0 | **4.5** | **2.5** | `magpie-deck` 具 Tier-1 手表 `RemoteInput` 与防重放 `fenceToken`，但 IM 外推与穿戴 Tier-2 断链 |
| **12. 工具集成** | 3.5 | 4.5 | 3.5 | 3.5 | **5.0** | **2.0** | Orca 统管 11 家 MCP+HTTP 零泄密代理+Skills+浏览器+CUA；`magpie-deck` 缺 Skill/MCP 统一管理面 |
| **13. 插件扩展** | 3.0 | 3.0 | 3.5 | 3.5 | **4.5** | **1.5** | `magpie-deck` 的外部 RPC 未强制权限、泄漏 `HOME`，且 5 个内置插件开关为空闭包假桩 |
| **14. 数据持久化** | 3.5 | 4.5 | 2.5 | 4.0 | **4.5** | **1.5** | `magpie-deck` 虽建 9 张 SQLite 表，但 `usage_ledger` 0 查询、`sessions` 只写不读，配置/凭据混放 |
| **15. 安全和权限** | 3.5 | 3.5 | 3.0 | 3.0 | **4.5** | **2.5** | `magpie-deck` `fenceToken` 与 `rk>=2` 熔断设计极好（L1），但被 `csp:null`、明文 IM 密钥、外部插件越权拖累 |
| **16. 性能与稳定性** | 4.2 | 4.0 | 2.0 | 3.5 | **4.0** | **2.0** | `magpie-hud` 经 `263` 单测与 226 文件基准验证极稳；`magpie-deck` 每次轮询重扫 JSONL+全量扫描且无前端测试 |
| **综合均值** | **3.06** | **3.22** | **2.31** | **2.94** | **4.25** | **1.78** | **MapleOS 必须融合：Orca 的工作站骨架 + `magpie-hud` 的真值与 Win32 HUD + `dsh-pet`/`Coopanion` 交互灵魂** |

---

## 5. 核心结论清单（直击本质，指导重构）

### 5.1 目标产品当前最落后的 10 项能力
1. **桌面悬浮窗口（HUD & Pet Stage）Win32 无边框透明合成机制失效**（直接产生白色/浅蓝系统标题栏遮挡屏幕）。
2. **完全缺失第一等 `Project` 模型与上下文工作台**（用户只能在 388 个平铺会话中大海捞针）。
3. **Agent `Definition / Instance / Task` 三态彻底混为一谈，无受监管生命周期**（`launcher.rs` 丢弃句柄）。
4. **多 Agent 协作彻底为空（`0/5`）**：既无 DAG 任务编排、子任务委派，也无上下文/成果交接，只有假纸飞机。
5. **HUD 展示与交互倒退回冷计数 (`0/388 Agents Deck`)**：丢掉了 `magpie-hud` 的活跃聚焦、4 态自适应、`DockEnds` 与多问题批复。
6. **多桌宠沦为 6 只静止且重名（`羽伴`）的黑鸟贴片**：物理循环与社交引擎未接线，与 Agent 角色和工具执行脱节。
7. **Bot 生态无“智能实体”能力**：缺乏角色灵魂/记忆、自动化日程、工具调用与跨渠道（企微外推、QQ 官方等未接线）协同。
8. **多设备 Mesh 停留在在线即时转发**：无持久化同步队列、移动端无持久化状态、无明确的“远端执行 vs 远端展示”模型、Android Tier-2 桥为空桩。
9. **持久化与扩展边界漏洞**：`usage_ledger` 空置、全表无分页、外部插件可直读 `HOME/daemon.token`、内置插件开关造假、WebView `csp: null`。
10. **Cockpit 主界面缺乏设计克制与信息架构重心**：8 个平铺后台标签掩盖了真正的核心工作流（项目 → Agent → 会话 → 交付成果）。

### 5.2 参考项目最值得借鉴的 10 项设计
1. **`magpie-hud` 的 5 层 Win32 无边框透明 WebView2 守护栈**：`WS_EX_NOREDIRECTIONBITMAP` + 同步 `ShowWindow(SW_SHOWNOACTIVATE)` + 样式 bitmask 自愈校验 + 首帧双 `rAF` 现身。
2. **`orca` 的 `Project -> Workspace(Git Worktree / Folder) -> Structured Chat <-> Terminal` 三级协同主视图**与安静克制的 Monochrome 设计规范。
3. **`orca` 的轻量可落地多 Agent 编排模型**：`Run + Task DAG(deps) + Dispatch + Mailbox + Decision Gate`，以及“Worker 默认不可自批权限，除非明确授权 Coordinator”的安全哲学。
4. **`agent-hud-open` 的 HUD 信息密度微设计**：`AgentMark` 运行态变形、`DockEnds(head/tail)` 自动收容与 `FadeRing` 倒计时、SVG+流光边缘提示、真实驱动的 `FlightLayer` 纸飞机。
5. **`magpie-hud` 的全双工真值诚实内核**：`source.kind` 溯源 + `mtime` 强制 `unknown` + 闭集 `unknown.reason` + 不可变事件时刻快照计费 + 双域账本。
6. **`dsh-pet` 的零 LLM 成本工具口语转译器与 1.5s 完工沉降门控**：用纯确定性规则把 `tool/call`、`git` 状态变为有温度的小宠播报且绝不误泄露参数密钥。
7. **`orca` 的 `HostAuthority` 执行宿主与展示端严格解耦模型** + X25519 E2EE v2 + 24h 离线缓冲与自研轻量 Web/Mobile 控制流。
8. **`orca` 的“版本随行 Discovery Stub” Skill 与 Zero-Secret HTTP MCP Bridge**（不往 Agent 环境变量注入明文密钥）。
9. **`Coopanion` 的以人为先执行让权 + 透明 Git 提交版 Markdown 记忆 (`SOUL.md`/`MEMORY.md`/`PARTNER.md`) + 5 级 `WakeBus`**。
10. **`Coopanion` 的免低级钩子 Windows 游标穿透租约 + `dsh-pet` 多屏工作区并集物理边界 + 全屏退让机制**。

### 5.3 模块去留裁决：保留 / 合并 / 推倒重做 / 差异化王牌
- **坚决保留并升华（Core Assets）**：`magpie-contracts`（诚实契约与 `fenceToken`）、`magpie-truth`（Zstd/JSONL/SQLite 事件折叠）、`magpie-delivery`（无侵入写回通道）、`magpie-usage` 计价模型、`magpie-workbench` 的 `portable-pty` 与隐藏 Git Ref 快照、`magpie-mesh` Ed25519+TOFU TLS 核心、`magpie-wearable` `<512B` 帧与 `rk>=2` 硬件熔断、`magpie-hud` 桥接兼容性。
- **合并收敛（Consolidate）**：将零散的 `会话列表 + T3 Workbench + Diff + 检查点` 合并进统一的 **Project & Session 工作区**；将 `桌宠舞台 + 衣橱` 与 `HUD 设置` 合并为统一 **Ambient Presence（桌面伴随层）**；将 `plugin-sdk` + 内置模块统一接入真正的 **Capability-Gated Plugin Host v2**（删除 5 个空闭包假插件）。
- **推倒重做（Rewrite from Scratch）**：
  1. 重写 `apps/desktop-tauri` 的 Win32 透明悬浮窗创建/管理与更新器、`try_attach_existing_daemon`；
  2. 推倒重做 `CockpitApp.tsx` 与 `HudView.tsx`、`PetSvg.tsx`、`pet-strip`；
  3. 替换 `launcher.rs` 无人看管的 `Stdio::null()` 启动器为有监督的 `AgentSupervisor`；
  4. 重建规范化的 SQLite WAL 核心领域 Schema（彻底启用 `usage_ledger` 并废除只写废表）。
- **MapleOS 不可复制的核心差异化优势**：
  1. **国内与多端极致全通路**：唯一原生打通 **PC（Rust+Tauri 极轻单核）+ 手机（Flutter）+ 任意百元/旗舰手环（`RemoteInput` 离线可用 + 高危物理熔断）+ 微信/企微/QQ/B站** 的跨端工作站；
  2. **真值诚实性与双零干涉**：既可像 Orca 一样创建/编排本地及跨机 Agent 协作完成项目，又绝不强迫用户把 API Key、模型路由和提示词交给工作站托管，所有监控数据 100% 附带证据链与不可篡改时间戳账本；
  3. **有灵魂且不打扰的生态伴随层**：行业内唯一做到 **4 态自适应 HUD + 1:1 绑定工作流的多桌宠编队 + 纸飞机真实跨 Agent 传话 + 3D 热敏交接小票** 且空闲 CPU < 1% 的 AI Native 工作站。
