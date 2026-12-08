# Contributing to Magpie Deck (`鹊枢`)

<p align="center">
  <strong>English</strong> · <a href="./CONTRIBUTING.zh-CN.md">简体中文</a> · <a href="./.github/README.md">README (EN)</a>
</p>

Thank you for contributing to **Magpie Deck (`鹊枢`)**! Bug fixes, contract refinements, new truth/quota adapters, wearable/IM plugins, i18n updates, and test coverage improvements are warmly welcome via GitHub Issues and Pull Requests.

---

## 1. Prerequisites & Local Setup

- **Node.js `>= 22.0.0`** (uses built-in `node:sqlite`, `node:test`, `node:crypto`, `node:http`, `node:worker_threads`, and native ESM `.mjs`)
- **Git**

```bash
# 1. Fork and clone the repository
git clone https://github.com/<your-username>/magpie-deck.git
cd magpie-deck
npm install

# 2. Run the cross-platform workspace test suite (zero-build, zero third-party deps in M0)
npm test

# 3. Run honesty, compliance, handshake smoke, and soak gates
npm run check:honesty
npm run check:compliance
npm run smoke:handshake
npm run soak:test
```

## 2. Engineering & Compliance Red Lines

1. **Truth Honesty Invariant**:
   - Every unified session MUST declare `source.kind`.
   - `source.kind === "mtime"` MUST force `phase === "unknown"`.
   - When `phase === "unknown"` with a non-`mtime`/`none` source, `unknown.reason` MUST use a closed-set code (`no-truth-source`, `no-evidence`, `unread`, `tap-mismatch`, `decode:<reason>`, `seq-gap:<detail>`) without whitespace prose.
   - Never fabricate `$0.00` for unpriced usage (`costUsd = null`, `costQuality = "unknown"`) or `0%` for missing quota percentages (`"unknown"`).
2. **Dual Non-Interference Rule**: Never read, modify, or manage any Agent's model provider, API key, prompt template, or gateway routing configuration.
3. **Approval Fence & High-Risk Circuit Breaker**: `fenceToken` must remain monotonically increasing (`409 FENCE_CONFLICT` on stale/replayed/expired consumes). `high` / `critical` risk approvals on wearable or IM surfaces must return `403 HIGH_RISK_CIRCUIT_BREAKER` for non-`deny` actions.
4. **AGPL-3.0 Clean-Room Isolation**: Strictly **zero** code, prompts, configuration, or assets copied from `Coopanion`, `Cortico`, or `wechat-download-api`.
5. **Package Licensing**: Every workspace package under `packages/*` and `apps/*` must declare `"license": "SEE LICENSE IN LICENSE"` in `package.json` and include a copy of `LICENSE`.
6. **Privacy**: Never commit real tokens, cookies, API keys, `.env`, `secrets/`, or personal machine paths.

## 3. Verification Gate

Before opening a PR, verify all gates pass:

```bash
npm test
npm run check:honesty
npm run check:compliance
npm run smoke:handshake
npm run soak:test
```

## 4. License & Author Contact

By submitting a Pull Request, you agree that your contributions are licensed under the **[Magpie Deck Community License v1.0](./LICENSE)** (`Copyright (c) 2026 鸿枫 (hongmaple)`).

- Author: **鸿枫 / hongmaple** · Website: [https://scale-os.hongmaple.top/](https://scale-os.hongmaple.top/)
- Commercial Licensing Email: `2496155694@qq.com` · WeChat: `mapleCx330` · QQ: `2496155694`
- Technical Discussion QQ Group: `628043364` (technical discussion only; commercial licensing via email, website, or author WeChat/QQ)
