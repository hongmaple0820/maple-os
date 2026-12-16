# AGENTS.md — Magpie Deck (鹊枢 v2.1)

`magpie-deck` 是面向多设备极客与 AI 原生开发者的跨端多 Agent 实时指挥甲板、灵动桌面 HUD 与多桌宠协作舞台（纯 Rust Cargo Workspace 微内核 + Tauri 2 单体原生安装包 + Vite/React/TS 前端 + Flutter 原生移动端），遵循 [magpie-deck-v2-master-plan.md](docs/magpie-deck-v2-master-plan.md) v2.1 定稿方案与分阶段垂直闭环 GA 路线图。

## 常用验收命令

- Rust 全量工作区单测：`cargo test --workspace`（或 `npm test`）
- 真值诚实性门禁：`npm run check:honesty`（`node scripts/check-honesty.mjs`）
- 开源合规静态门禁：`npm run check:compliance`（`node scripts/check-compliance.mjs`）
- `magpie-hud` 零降级反代桥接验收：在 `e:\project\maple\magpie-plugin-pack\plugins\magpie-hud` 执行 `npm test && npm run check`

## 核心工程红线

1. **真值诚实性铁律**：
   - 每条会话必须包含 `source.kind`；
   - `source.kind === "mtime"` 时 `phase` 必须强制为 `"unknown"`（且 `verified = false`）；
   - 非 `mtime`/`none` 来源且 `phase === "unknown"` 时必须携带闭集 `unknown.reason` 代码（`no-truth-source` / `no-evidence` / `unread` / `tap-mismatch` / `decode:<reason>` / `seq-gap:<detail>`），禁止空白散文；
   - 缺失价格表的模型用量保持 `cost_usd = None`（`costUsd = null`）与 `costQuality = "unknown"`，缺失额度百分比保持 `None`/`null`，严禁伪造 `$0.00` 或 `0%`。
2. **混合双轨零干涉原则**：
   - 对外部编码 Agent CLI（`claude`、`codex`、`opencode`、`gemini`、`qwen`、`dsh` 等）：严禁读取、修改或劫持其既有模型供应商、API Key、Prompt 模板或网关路由配置；仅允许按次透传安全 CLI 参数（如 `--model`、思考深度）。
   - 对原生内置对话、Bot 私聊/群聊与可选 LLM 编排节点：允许用户在鹊枢配置内显式配置 OpenAI / Anthropic 兼容 Provider；密钥在 `~/.magpie-deck` 中经 DPAPI/本地保护落盘，严禁通过 HTTP 接口返回明文密钥，严禁注入外部插件进程或外部 CLI 环境变量。
3. **审批栅栏与熔断**：`fenceToken` 全局/每环境严格单调自增，冲突/重放/过期返回 `409 FENCE_CONFLICT`；`high`/`critical`（`rk >= 2`）风险指令在手环/IM 渠道禁止一键放行，返回 `403 HIGH_RISK_CIRCUIT_BREAKER`（仅允许 `deny`）。
4. **反纸糊与零假闭环铁律**：
   - 严禁空壳模块充数（禁止仅返回占位对象或空闭包）；
   - 正式发布二进制严禁默认注入写死的假会话、假额度或假消费；
   - 主 UI 界面严禁留存任何调试/造数按钮；
   - 严禁破坏既有 `magpie-hud` 插件能力；
   - 严禁未过当前阶段 Exit Criteria 与 `@verifier` 验收就提前铺开后续阶段代码。
5. **AGPL-3.0 洁净室隔离**：严禁复制或引入 `Coopanion`、`Cortico` 或 `wechat-download-api` 的源码、提示词或素材。
6. **开源合规（`maple-strike` 8 项规范）**：Rust Crate 通过 `license-file` 指向根目录 `LICENSE`，Node/TS 子包保持 `"license": "SEE LICENSE IN LICENSE"` 并内置 `LICENSE` 副本；严禁触碰 `.env`、`secrets/`、或将真实 Token/Cookie/本机路径提交入库。
