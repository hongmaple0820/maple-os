## 变更摘要 / Summary

<!-- 请简述本次 PR 解决的问题或新增的能力 / Briefly describe what this PR changes and why -->

- 涉及工作区范围 / Affected workspace scope:
  - [ ] `packages/contracts` (`@magpie-deck/contracts`)
  - [ ] `packages/i18n` (`@magpie-deck/i18n`)
  - [ ] `packages/plugin-sdk` (`@magpie-deck/plugin-sdk`)
  - [ ] `packages/core` (`@magpie-deck/core`)
  - [ ] `apps/daemon` (`@magpie-deck/daemon`)
  - [ ] `scripts/` · `docs/` · `.github/`

## 关联 Issue / Related Issue

Closes #

## 合规与验证清单 / Verification & Compliance Checklist

- [ ] `npm test` 全部通过
- [ ] `npm run check:honesty` 违例为 0
- [ ] `npm run check:compliance` 通过（`maple-strike` 8 项规范全检）
- [ ] `npm run smoke:handshake` 与 `npm run soak:test` 通过
- [ ] **AGPL-3.0 Clean-Room Check / 洁净室核查**：确认本次 PR 未复制、导入或衍生任何来自 `Coopanion`（AGPL-3.0）、`Cortico` 或 `wechat-download-api`（AGPL-3.0）的源码、配置、提示词或素材 / Confirmed zero code, prompts, or assets copied from `Coopanion` or `wechat-download-api`
- [ ] 未包含真实 Cookie、Token、API Key、`.env`、`secrets/` 或个人本机路径
