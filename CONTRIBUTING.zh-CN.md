# 参与开源贡献 · Magpie Deck（鹊枢）

<p align="center">
  <a href="./CONTRIBUTING.md">English</a> · <strong>简体中文</strong> · <a href="./README.md">简体中文 README</a>
</p>

感谢你关注 **鹊枢（Magpie Deck）**！无论是修复缺陷、完善共享契约、补充会话真值与额度适配器、扩展手环/IM 插件、优化双语词典还是补充自动化测试，都欢迎提交 Issue 与 Pull Request。

---

## 1. 环境准备与本地验证

- **Node.js `>= 22.0.0`**（直接使用内置 `node:sqlite`、`node:test`、`node:crypto`、`node:http`、`node:worker_threads` 与纯 ESM `.mjs`）
- **Git**

```bash
# 1. Fork 并克隆仓库
git clone https://github.com/<你的用户名>/magpie-deck.git
cd magpie-deck
npm install

# 2. 跨平台运行全部工作区单元测试（M0 阶段零第三方依赖、零构建）
npm test

# 3. 运行诚实性、合规、握手冒烟与压缩浸泡门禁
npm run check:honesty
npm run check:compliance
npm run smoke:handshake
npm run soak:test
```

## 2. 工程规范与不可逾越的红线

1. **真值诚实性铁律**：
   - 每条会话必须带有 `source.kind`；
   - `source.kind === "mtime"` 时 `phase` 必须强制为 `"unknown"`；
   - 非 `mtime`/`none` 来源且 `phase === "unknown"` 时，必须提供闭集 `unknown.reason` 代码（`no-truth-source` / `no-evidence` / `unread` / `tap-mismatch` / `decode:<reason>` / `seq-gap:<detail>`），禁止含空白字符的散文；
   - 未定价模型用量保持 `costUsd = null` 与 `costQuality = "unknown"`，缺失额度保持 `"unknown"`，绝不伪造 `$0.00` 或 `0%`。
2. **双零干涉原则**：绝不读取、修改或托管任何 Agent 的模型供应商、API Key、Prompt 模板或网关路由配置。
3. **审批幂等锁与高危熔断**：`fenceToken` 严格单调递增（过期/重放/冲突返回 `409 FENCE_CONFLICT`）；手环与 IM 渠道面对 `high`/`critical` 风险指令禁止一键放行（返回 `403 HIGH_RISK_CIRCUIT_BREAKER`，仅允许 `deny`）。
4. **AGPL-3.0 洁净室隔离**：严禁复制或引入 `Coopanion`、`Cortico` 或 `wechat-download-api` 的任何源码、提示词、配置或美术/音频素材。
5. **开源协议合规**：`packages/*` 与 `apps/*` 下每个工作区子包的 `package.json` 必须设为 `"license": "SEE LICENSE IN LICENSE"` 并内置 `LICENSE` 副本。
6. **隐私与安全**：严禁提交真实 Token、Cookie、API Key、`.env`、`secrets/` 或个人本机盘符路径。

## 3. 提交 PR 前全量门禁

```bash
npm test
npm run check:honesty
npm run check:compliance
npm run smoke:handshake
npm run soak:test
```

## 4. 贡献许可与作者联系

提交 Pull Request 即表示你同意你的贡献代码依据 **[《Magpie Deck 社区许可协议 v1.0》](./LICENSE)**（`Copyright (c) 2026 鸿枫 (hongmaple)`）发布。

- 作者：**鸿枫 / hongmaple** · 官网：[https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- 商业授权邮箱：`2496155694@qq.com` · 微信：`mapleCx330` · QQ：`2496155694`
- 技术交流 QQ 群：`628043364`（仅限技术交流；商业授权请走邮箱、官网或联系作者微信/QQ）
