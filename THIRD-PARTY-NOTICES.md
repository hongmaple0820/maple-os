# Third-Party Notices & Clean-Room Attribution

Magpie Deck (`鹊枢`) is built on Node.js `>= 22.0.0` built-in ESM modules (`node:sqlite`, `node:crypto`, `node:http`, `node:worker_threads`, `node:child_process`, `node:test`) with zero third-party npm runtime dependencies in M0.

## 1. Open-Source Architectural Acknowledgments

The following permissively licensed open-source projects served as architectural and specification references during the design of Magpie Deck:

- **t3code** — MIT License  
  Referenced concepts: event-sourced single-transaction state progression, persistent `environmentId`, URL fragment pairing secrets, TLS/WSS anti-downgrade rules, and cross-device shared contracts.
- **usage-float** — MIT License  
  Referenced concepts: immutable event-time cost snapshots (`exact` / `backfilled` / `approximate` / `unknown` quality classification) without fabricating `$0.00` for unpriced models.
- **agent-hud-open** — Apache License 2.0  
  Referenced concepts: strict session truth honesty invariants (`source.kind` tracking, `mtime` honesty downgrade, closed-set `unknown.reason` codes) and CI honesty gate verification.
- **Magpie Plugin Pack (`magpie-hud` / `magpie-nest`)** — Magpie Plugin Pack Community License v1.0 (`Copyright (c) 2026 鸿枫 (hongmaple)`)  
  Upstream companion ecosystem sharing the 10-tool MCP contract surface and `daemon.lock` dual-mode bridge protocol.

## 2. AGPL-3.0 Clean-Room Isolation Declaration

Magpie Deck maintains strict **AGPL-3.0 clean-room isolation**:

- **Zero code, configuration, prompt templates, frameworks, or media/audio assets** from `Coopanion` (AGPL-3.0), `Cortico`, or `wechat-download-api` (AGPL-3.0) are copied, bundled, imported, or derived in this repository.
- All runtime subsystems in `packages/*`, `apps/*`, `scripts/*`, and `docs/*` are independently authored under the Magpie Deck Community License v1.0 (`Copyright (c) 2026 鸿枫 (hongmaple)`).
