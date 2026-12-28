//! Built-in 6 Standard External Agent Skills accompanying MapleOS Native MCP Gateway (`POST /mcp`).
//!
//! Strictly separates MCP (runtime capability invocation protocol) from Skills (operational workflow
//! guides teaching external agents how to safely discover, invoke, await approval, and audit MapleOS).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapleSkillMeta {
    pub id: String,
    pub name: String,
    pub name_zh: String,
    pub summary: String,
    pub summary_zh: String,
    pub mcp_tools: Vec<String>,
    pub min_permission_level: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapleSkillDocument {
    #[serde(flatten)]
    pub meta: MapleSkillMeta,
    pub markdown: String,
}

pub fn builtin_maple_skills(host_name: &str, http_port: u16) -> Vec<MapleSkillDocument> {
    let endpoint = format!("http://127.0.0.1:{http_port}/mcp");
    let specs: Vec<(MapleSkillMeta, String)> = vec![
        (
            MapleSkillMeta {
                id: "maple-device-control".to_string(),
                name: "MapleOS Device Control".to_string(),
                name_zh: "MapleOS 设备管理与手机控机".to_string(),
                summary: "Inspect paired PC/Android Mesh devices and dispatch signed non-ADB device tasks under dual SafetyGate consent.".to_string(),
                summary_zh: "查询已配对多端设备，经 PC 审批栅栏 + 手机 SafetyGate 显式授权下发非 ADB 受控任务。".to_string(),
                mcp_tools: vec![
                    "maple_list_devices".to_string(),
                    "maple_dispatch_device_task".to_string(),
                    "maple_get_invocation".to_string(),
                ],
                min_permission_level: "execute".to_string(),
                version: "1.0.0".to_string(),
            },
            format!(
                r#"---
name: maple-device-control
description: Inspect paired MapleOS PC/Android Mesh peers and dispatch controlled non-ADB device tasks through the native MCP Gateway.
version: 1.0.0
---

# MapleOS Device Control Skill

Use this skill when interacting with the MapleOS workstation `{host_name}` and its paired cross-device Mesh network (PCs, Android Companion phones, wearables) via `{endpoint}`.

## Available MCP Tools
1. `maple_list_devices` (`readonly`, auto-allowed) — returns the local host and all paired Mesh peers with `environmentId`, `connected`, and `authorityRole`.
2. `maple_dispatch_device_task` (`execute`, approval-gated) — dispatches a signed Ed25519 task over Pinned-TLS WSS to a connected Android Companion phone (`capture_ui_tree`, `list_apps`, `get_notifications`, `launch_app`, `open_deeplink`, `execute_action`, `read_clipboard`, `write_clipboard`).
3. `maple_get_invocation` (`readonly`) — polls invocation status (`awaiting_approval` -> `running` -> `completed` | `denied` | `failed`).

## Safe Operating Protocol
1. Always call `maple_list_devices` first to verify the target `environmentId` is `connected: true`.
2. Mutating actions (`launch_app`, `open_deeplink`, `execute_action`, `write_clipboard`) are classified as **High risk (`rk >= 2`)**:
   - PC approval fence blocks wrist/IM one-tap approve (`403 HIGH_RISK_CIRCUIT_BREAKER`).
   - Target Android phone enforces local `CompanionSafetyGate` explicit user confirmation and blocks banking/payment/password packages (`SENSITIVE_PACKAGE_BLOCKED`).
3. When `tools/call` returns `status: "awaiting_approval"`, DO NOT retry blindly; inform the user of the `fenceToken` and poll `maple_get_invocation` with `invocationId`.
"#
            ),
        ),
        (
            MapleSkillMeta {
                id: "maple-agent-control".to_string(),
                name: "MapleOS Agent Control".to_string(),
                name_zh: "MapleOS 多 Agent 控台".to_string(),
                summary: "Inspect detected Agent runtimes, honest capability matrices, templates, and supervised live instances.".to_string(),
                summary_zh: "探测本机与多端 Agent 平台能力声明矩阵、模板定义与受监管运行实例。".to_string(),
                mcp_tools: vec![
                    "maple_status".to_string(),
                    "maple_list_agents".to_string(),
                    "maple_list_sessions".to_string(),
                ],
                min_permission_level: "readonly".to_string(),
                version: "1.0.0".to_string(),
            },
            format!(
                r#"---
name: maple-agent-control
description: Discover installed Agent runtimes, live supervised instances, and platform capabilities inside MapleOS.
version: 1.0.0
---

# MapleOS Agent Control Skill

Endpoint: `{endpoint}` (Host: `{host_name}`)

## Workflow
1. Call `maple_status` to check active permission tier (`activeLevel` / `maxLevel`), pending approvals, and session counts.
2. Call `maple_list_agents` to inspect detected CLIs (`claude`, `codex`, `opencode`, `gemini`, `qwen`, `dsh`, `hermes`, `agy`), saved `definitions`, and supervised `liveInstances`.
3. Respect MapleOS **Double-Zero-Interference**: never attempt to read or rewrite third-party CLI API keys or provider config files.
4. Distinguish clearly between static Agent definitions, live supervised instances, and active sessions (`maple_list_sessions`).
"#
            ),
        ),
        (
            MapleSkillMeta {
                id: "maple-session-workspace".to_string(),
                name: "MapleOS Session Workspace".to_string(),
                name_zh: "MapleOS 会话与任务投递".to_string(),
                summary: "Query active/indexed sessions with truth honesty labels and deliver prompts to target sessions safely.".to_string(),
                summary_zh: "按真值诚实口径检索本地与远程会话，并经审批栅栏向目标 Agent 会话投递指令。".to_string(),
                mcp_tools: vec![
                    "maple_list_sessions".to_string(),
                    "maple_send_session_prompt".to_string(),
                    "maple_get_invocation".to_string(),
                ],
                min_permission_level: "execute".to_string(),
                version: "1.0.0".to_string(),
            },
            format!(
                r#"---
name: maple-session-workspace
description: List local/remote MapleOS agent sessions with truth-source honesty metadata and send prompts under approval governance.
version: 1.0.0
---

# MapleOS Session Workspace Skill

Endpoint: `{endpoint}` (Host: `{host_name}`)

## Rules
1. Call `maple_list_sessions` (`activeOnly: true` for live tasks) before sending any prompt.
2. Always check `source.kind` and `phase`:
   - If `source.kind == "mtime"`, `phase` is honestly `"unknown"` and `verified == false`; do not claim the session is actively running.
3. Call `maple_send_session_prompt` with exact `to` (`sessionId`) and concise `text`.
4. Poll `maple_get_invocation` after approval to confirm delivery state (`queued` / `started` / `refused`).
"#
            ),
        ),
        (
            MapleSkillMeta {
                id: "maple-file-workspace".to_string(),
                name: "MapleOS File Workspace".to_string(),
                name_zh: "MapleOS 受控文件工作区".to_string(),
                summary: "Read, list, and atomically write files strictly inside authorized MapleOS workspace roots.".to_string(),
                summary_zh: "在授权工作区目录边界内安全浏览、读取和经审批原子写入文件。".to_string(),
                mcp_tools: vec![
                    "maple_list_dir".to_string(),
                    "maple_read_file".to_string(),
                    "maple_write_file".to_string(),
                    "maple_get_invocation".to_string(),
                ],
                min_permission_level: "workspace_write".to_string(),
                version: "1.0.0".to_string(),
            },
            format!(
                r#"---
name: maple-file-workspace
description: Read, list, and approval-gated write files inside authorized MapleOS workspaceRoots without touching protected secrets.
version: 1.0.0
---

# MapleOS File Workspace Skill

Endpoint: `{endpoint}` (Host: `{host_name}`)

## Capabilities & Boundaries
- `maple_list_dir` and `maple_read_file` require `readonly` permission and auto-approve on non-sensitive files.
- `maple_write_file` requires `workspace_write` permission and always triggers a human approval fence (`gwtool_*`).
- Path traversal (`..`), paths outside `workspaceRoots`, and `daemon.token` are physically blocked (`WORKSPACE_BOUNDARY_DENIED` / `SECRET_STORE_PROTECTED`).
- Sensitive paths (`.env`, `secrets/`, `*.pem`, `*.key`) automatically escalate to High risk.
"#
            ),
        ),
        (
            MapleSkillMeta {
                id: "maple-terminal-exec".to_string(),
                name: "MapleOS Terminal Execution".to_string(),
                name_zh: "MapleOS 受控终端与权限切换".to_string(),
                summary: "Execute bounded shell commands and inspect or switch the 4-tier permission level within host ceiling.".to_string(),
                summary_zh: "在权限上限与单调审批栅栏约束下执行受控终端命令与 4 级权限管理。".to_string(),
                mcp_tools: vec![
                    "maple_permission".to_string(),
                    "maple_run_command".to_string(),
                    "maple_get_invocation".to_string(),
                ],
                min_permission_level: "execute".to_string(),
                version: "1.0.0".to_string(),
            },
            format!(
                r#"---
name: maple-terminal-exec
description: Run approval-gated shell commands inside MapleOS workspaces and manage 4-tier permissions within maxLevel ceiling.
version: 1.0.0
---

# MapleOS Terminal Execution Skill

Endpoint: `{endpoint}` (Host: `{host_name}`)

## Protocol
1. Inspect active permissions via `maple_permission` (`action: "get"`).
2. Never attempt to exceed `maxLevel`; escalating `activeLevel` via `maple_permission` (`action: "set"`) requires High-risk human approval.
3. Run bounded commands via `maple_run_command` (`command`, optional `cwd`, `timeoutMs <= 120000`).
4. Destructive commands (`rm -rf`, `git push --force`, `git reset --hard`, etc.) escalate to `Critical` risk and are blocked from wrist/IM one-tap approval.
"#
            ),
        ),
        (
            MapleSkillMeta {
                id: "maple-workflow-governance".to_string(),
                name: "MapleOS Workflow Governance".to_string(),
                name_zh: "MapleOS 工作流与 SCALE 治理".to_string(),
                summary: "Discover and launch the 5 built-in SCALE-governed MapleOS workflows with approval gates and evidence tracking.".to_string(),
                summary_zh: "查询并启动 5 大开箱 SCALE 治理工作流（开发/调研/个人/多设备/治理审计）并沉淀验证证据。".to_string(),
                mcp_tools: vec![
                    "maple_list_workflows".to_string(),
                    "maple_launch_workflow".to_string(),
                    "maple_list_skills".to_string(),
                    "maple_get_invocation".to_string(),
                ],
                min_permission_level: "execute".to_string(),
                version: "1.0.0".to_string(),
            },
            format!(
                r#"---
name: maple-workflow-governance
description: Inspect and launch MapleOS built-in SCALE-governed workflows (software-delivery, research-analysis, personal-task, multi-device-collab, agent-governance).
version: 1.0.0
---

# MapleOS Workflow Governance Skill

Endpoint: `{endpoint}` (Host: `{host_name}`)

## Built-In Workflows
1. `software-delivery` — Requirements -> Gated Plan -> Parallel Build & Test -> Independent Review (SCALE G0-G5, G18-G19).
2. `research-analysis` — Evidence Collection -> Tech & Risk Analysis -> Cross-Verification -> Decision Brief.
3. `personal-task` — Triage -> Confirmed Action Plan -> Execution -> Verified Notification.
4. `multi-device-collab` — Device Selection -> Cross-Device Gate -> Remote Execution -> Sync.
5. `agent-governance` — Policy Preflight -> Tool & Security Audit -> Evidence Ledger -> Human Sign-Off.

## Execution Steps
1. Call `maple_list_workflows` to inspect steps, SCALE adapter status, and required gates.
2. Call `maple_launch_workflow` with `workflowId`, `objective`, and optional `projectId`.
3. Await approval via `maple_get_invocation`, then monitor task DAG convergence and governance evidence in MapleOS.
"#
            ),
        ),
    ];

    specs
        .into_iter()
        .map(|(meta, markdown)| MapleSkillDocument { meta, markdown })
        .collect()
}

pub fn find_maple_skill(id: &str, host_name: &str, http_port: u16) -> Option<MapleSkillDocument> {
    let needle = id.trim();
    builtin_maple_skills(host_name, http_port)
        .into_iter()
        .find(|doc| doc.meta.id.eq_ignore_ascii_case(needle))
}

/// Atomically installs selected (or all 6) MapleOS Skills as `<target_root>/<skill-id>/SKILL.md`.
pub fn install_maple_skills_to_roots(
    host_name: &str,
    http_port: u16,
    target_roots: &[PathBuf],
    skill_ids: Option<&[String]>,
) -> Result<Vec<String>, String> {
    if target_roots.is_empty() {
        return Err("at least one target directory is required".to_string());
    }
    let all = builtin_maple_skills(host_name, http_port);
    let selected: Vec<MapleSkillDocument> = match skill_ids {
        Some(ids) if !ids.is_empty() => all
            .into_iter()
            .filter(|doc| ids.iter().any(|i| i.trim().eq_ignore_ascii_case(&doc.meta.id)))
            .collect(),
        _ => all,
    };
    if selected.is_empty() {
        return Err("no matching MapleOS skill IDs selected".to_string());
    }

    let mut written_paths = Vec::new();
    for root in target_roots {
        fs::create_dir_all(root)
            .map_err(|e| format!("create skill root `{}` failed: {e}", root.display()))?;
        for doc in &selected {
            let skill_dir = root.join(&doc.meta.id);
            fs::create_dir_all(&skill_dir).map_err(|e| {
                format!("create skill dir `{}` failed: {e}", skill_dir.display())
            })?;
            let target_file = skill_dir.join("SKILL.md");
            let tmp_file = skill_dir.join(format!(".SKILL.md.tmp.{}", Uuid::new_v4().simple()));
            fs::write(&tmp_file, doc.markdown.as_bytes()).map_err(|e| {
                format!("write temp skill file `{}` failed: {e}", tmp_file.display())
            })?;
            if let Err(e) = fs::rename(&tmp_file, &target_file) {
                let _ = fs::remove_file(&tmp_file);
                return Err(format!(
                    "atomic install `{}` failed: {e}",
                    target_file.display()
                ));
            }
            written_paths.push(target_file.to_string_lossy().to_string());
        }
    }

    Ok(written_paths)
}

pub fn default_external_skill_roots(agents_home: &Path) -> Vec<PathBuf> {
    vec![
        agents_home.join(".agents").join("skills"),
        agents_home.join(".claude").join("skills"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn six_builtin_skills_have_valid_frontmatter_and_install_atomically() {
        let docs = builtin_maple_skills("TEST-PC", 3478);
        assert_eq!(docs.len(), 6);
        for d in &docs {
            assert!(d.markdown.starts_with("---\nname: "));
            assert!(d.markdown.contains("http://127.0.0.1:3478/mcp"));
            assert!(!d.meta.mcp_tools.is_empty());
        }

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!("magpie-skills-install-{nanos}"));
        let written =
            install_maple_skills_to_roots("TEST-PC", 3478, std::slice::from_ref(&tmp), None)
                .unwrap();
        assert_eq!(written.len(), 6);
        for path in &written {
            assert!(Path::new(path).is_file());
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
