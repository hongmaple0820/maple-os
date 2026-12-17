# Third-Party Notices & Clean-Room Attribution

MapleOS (built on the `magpie-*` pure Rust Cargo Workspace microkernel `crates/*`) + Tauri 2 native shell + Vite/React/TypeScript UI + Flutter/Kotlin Android Companion (`apps/*`) maintains zero external Node.js runtime requirements for end users.

## 1. Open-Source Architectural Acknowledgments

The following permissively licensed open-source projects served as architectural and specification references during the design of MapleOS:

- **agent-hud-open** — Apache License 2.0  
  Referenced concepts: Rust multi-crate separation, strict session truth honesty invariants (`source.kind` tracking, `mtime` honesty downgrade, closed-set `unknown.reason` codes), screen-edge quota aura, paper-plane cross-session messaging, and CI honesty gate verification.
- **t3code** — MIT License  
  Referenced concepts: "bring your own existing CLI/subscription login without managing model providers" philosophy, event-sourced single-transaction state progression, hidden Git Ref turn snapshots, per-thread Git Worktree isolation, persistent `environmentId`, URL fragment pairing secrets, and TLS/WSS anti-downgrade rules.
- **usage-float** — MIT License  
  Referenced concepts: Tauri 2 native installers (`Setup.exe` / `.msi` / `.dmg`), dual-ring orb information density, and immutable event-time cost snapshots (`exact` / `backfilled` / `approximate` / `unknown` quality classification) without fabricating `$0.00` for unpriced models.
- **dsh-pet** — Design Reference  
  Referenced concepts: three-piece transparent video asset pipeline (`VP9-Alpha .webm` / `HEVC .mov`), multi-pet elastic collision physics, and local HTTP Pet Control API.
- **Magpie Plugin Pack (`magpie-hud` / `magpie-nest`)** — Magpie Plugin Pack Community License v1.0 (`Copyright (c) 2026 鸿枫 (hongmaple)`)  
  Upstream companion ecosystem sharing the 10-tool MCP contract surface, 105+ agent registry, 27 session scanners, real delivery channels, Obsidian/Ceramic design language, and `daemon.lock` authenticated proxy bridge protocol.

## 2. AGPL-3.0 Clean-Room Isolation Declaration

MapleOS maintains strict **AGPL-3.0 clean-room isolation**:

- **Zero code, configuration, prompt templates, frameworks, or media/audio assets** from `Coopanion` (AGPL-3.0), `Cortico`, or `wechat-download-api` (AGPL-3.0) are copied, bundled, imported, or derived in this repository.
- All runtime subsystems in `crates/*`, `apps/*`, `scripts/*`, and `docs/*` are independently authored under the MapleOS Community License v1.0 (`Copyright (c) 2026 鸿枫 (hongmaple)`).
