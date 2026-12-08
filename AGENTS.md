# AGENTS.md — Magpie Deck (鹊枢)

`magpie-deck` 是面向多设备极客与 AI 原生开发者的跨端多 Agent 实时指挥甲板微内核工作区（M0–M5 全阶段落地：19 个 Node.js >= 22 zero-build ESM 包 + `apps/desktop-rust` 原生舞台壳）。

## 常用验收命令

- 全量工作区单测：`npm test`（`node scripts/test-all.mjs`，覆盖 `packages/*`、`apps/*`、`plugins/*` 全部 19 个工作区包）
- 本地试跑演示：`npm run dev:demo`（启动预置多机/多宠/高低危审批/配对与 IM 绑定演示 Daemon）
- 双轨发版套件检验：`npm run release:test` / `npm run release:dry`（演练 npm + GitHub Releases 四平台离线发版流水线）
- 移动与穿戴原生构建：`npm run build:android` / `npm run build:harmony` / `npm run build:vela`
- 跨端桥接 E2E 联调：`node scripts/test-mobile-wear-e2e.mjs`
- Rust 原生舞台壳：`cd apps/desktop-rust && cargo test --release && cargo build --release`（支持 `--selftest-ipc` 与 `--selftest-hitlease`）
- 真值诚实性门禁：`npm run check:honesty`（`node scripts/check-honesty.mjs`）
- 开源合规静态门禁：`npm run check:compliance`（`node scripts/check-compliance.mjs`）
- 端到端握手与幂等锁冒烟：`npm run smoke:handshake`（`node scripts/smoke-handshake.mjs`）
- 长稳压缩浸泡验证：`npm run soak:test`（`node scripts/soak-compressed.mjs`）

## 核心工程红线

1. **真值诚实性铁律**：
   - 每条会话必须包含 `source.kind`；
   - `source.kind === "mtime"` 时 `phase` 必须强制为 `"unknown"`；
   - 非 `mtime`/`none` 来源且 `phase === "unknown"` 时必须携带闭集 `unknown.reason` 代码（`no-truth-source` / `no-evidence` / `unread` / `tap-mismatch` / `decode:<reason>` / `seq-gap:<detail>`），禁止空白散文；
   - 缺失价格表的模型用量保持 `costUsd = null` 与 `costQuality = "unknown"`，缺失额度百分比保持 `"unknown"`，严禁伪造 `$0.00` 或 `0%`。
2. **双零干涉原则**：严禁读取、修改或托管任何 Agent 的模型供应商、API Key、Prompt 模板或网关路由配置。
3. **审批栅栏与熔断**：`fenceToken` 全局/每环境严格单调自增，冲突/重放/过期返回 `409 FENCE_CONFLICT`；`high`/`critical` 风险指令在手环/IM 渠道禁止一键放行，返回 `403 HIGH_RISK_CIRCUIT_BREAKER`（仅允许 `deny`）。
4. **AGPL-3.0 洁净室隔离**：严禁复制或引入 `Coopanion`、`Cortico` 或 `wechat-download-api` 的源码、提示词或素材。
5. **开源合规**：所有工作区子包保持 `"license": "SEE LICENSE IN LICENSE"` 并内置 `LICENSE` 副本；严禁触碰 `.env`、`secrets/`、或将真实 Token/Cookie/本机路径提交入库。
