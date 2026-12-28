//! SCALE Engine Workflow Governance Adapter & 5 Built-In Core Workflows for MapleOS.
//!
//! Reuses `SCALE Engine` (`@hongmaple0820/scale-engine`) via a clean CLI adapter for gate
//! catalogs (G0–G23), preflight verification, and `.scale/evidence` persistence, while compiling
//! 5 built-in out-of-the-box workflows directly into `magpie-orchestrator` SQLite DAG runs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use magpie_orchestrator::{CollabMode, NewTaskInput, RunSnapshot, MAX_ALLOWED_DEPTH};
use magpie_workbench::launcher::resolve_cli_binary;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;
use uuid::Uuid;

use crate::collab_runner::trigger_run_execution;
use crate::server::{now_ms, AppState};
use crate::storage::{WorkflowEvidenceRecord, WorkflowRunRecord};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreWorkflowStep {
    pub key: String,
    pub title: String,
    pub title_zh: String,
    pub role: String,
    pub spec_md: String,
    pub deps: Vec<String>,
    pub requires_gate: bool,
    #[serde(default)]
    pub gate_stages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreWorkflowDefinition {
    pub id: String,
    pub name: String,
    pub name_zh: String,
    pub category: String,
    pub description: String,
    pub description_zh: String,
    pub collab_mode: CollabMode,
    pub scale_preset_ref: String,
    pub governance_gates: Vec<String>,
    pub default_use_worktree: bool,
    pub default_max_concurrency: u32,
    pub steps: Vec<CoreWorkflowStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScaleAdapterStatus {
    pub at: u64,
    pub available: bool,
    pub invocation_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ResolvedScaleCli {
    Binary(PathBuf),
    NodeScript { node: PathBuf, script: PathBuf },
}

impl ResolvedScaleCli {
    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::Binary(_) => "scale-binary",
            Self::NodeScript { .. } => "node-dist-cli",
        }
    }

    pub fn display_path(&self) -> String {
        match self {
            Self::Binary(p) => p.to_string_lossy().to_string(),
            Self::NodeScript { script, .. } => script.to_string_lossy().to_string(),
        }
    }
}

/// Returns the 5 built-in out-of-the-box MapleOS core workflows with explicit DAG dependencies
/// (depth strictly <= 3) and SCALE governance gates.
pub fn builtin_core_workflows() -> Vec<CoreWorkflowDefinition> {
    vec![
        CoreWorkflowDefinition {
            id: "software-delivery".to_string(),
            name: "Software Delivery".to_string(),
            name_zh: "软件开发工作流".to_string(),
            category: "engineering".to_string(),
            description: "Requirements analysis -> gated architecture plan -> parallel build & tests -> independent code review & acceptance.".to_string(),
            description_zh: "需求分析 → 人工审批架构规划 → 并行代码实现与测试 → 独立代码审查与验收。".to_string(),
            collab_mode: CollabMode::PlannerExec,
            scale_preset_ref: "basic-dev".to_string(),
            governance_gates: vec![
                "G1".to_string(),
                "G2".to_string(),
                "G3".to_string(),
                "G0".to_string(),
                "G4".to_string(),
                "G5".to_string(),
                "G18".to_string(),
                "G19".to_string(),
            ],
            default_use_worktree: true,
            default_max_concurrency: 2,
            steps: vec![
                CoreWorkflowStep {
                    key: "analyze".to_string(),
                    title: "Requirements & Boundary Analysis".to_string(),
                    title_zh: "需求分析与边界锁定".to_string(),
                    role: "analyst".to_string(),
                    spec_md: "Inspect affected modules, existing contracts, and constraints; list explicit acceptance criteria and risks (SCALE G1).".to_string(),
                    deps: vec![],
                    requires_gate: false,
                    gate_stages: vec!["G1".to_string()],
                },
                CoreWorkflowStep {
                    key: "plan".to_string(),
                    title: "Architecture Plan & Rollback Design".to_string(),
                    title_zh: "任务规划与回滚方案".to_string(),
                    role: "planner".to_string(),
                    spec_md: "Produce an executable step-by-step plan covering file boundaries, test strategy, and rollback path (SCALE G2).".to_string(),
                    deps: vec!["analyze".to_string()],
                    requires_gate: true,
                    gate_stages: vec!["G2".to_string()],
                },
                CoreWorkflowStep {
                    key: "implement".to_string(),
                    title: "Code Implementation".to_string(),
                    title_zh: "代码实现".to_string(),
                    role: "builder".to_string(),
                    spec_md: "Implement the approved plan inside an isolated worktree without breaking public contracts (SCALE G0/G4).".to_string(),
                    deps: vec!["plan".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G0".to_string(), "G4".to_string()],
                },
                CoreWorkflowStep {
                    key: "test".to_string(),
                    title: "Automated Test Suite".to_string(),
                    title_zh: "测试编写与验证".to_string(),
                    role: "tester".to_string(),
                    spec_md: "Author unit/integration tests covering edge cases and record real command exit codes as evidence (SCALE G3/G5/G18).".to_string(),
                    deps: vec!["plan".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G3".to_string(), "G5".to_string(), "G18".to_string()],
                },
                CoreWorkflowStep {
                    key: "review_verify".to_string(),
                    title: "Code Review, Fix & Acceptance".to_string(),
                    title_zh: "代码审查与最终验收".to_string(),
                    role: "reviewer".to_string(),
                    spec_md: "Independently review diffs, verify all tests/gates pass honestly, and summarize deliverable evidence (SCALE G19).".to_string(),
                    deps: vec!["implement".to_string(), "test".to_string()],
                    requires_gate: true,
                    gate_stages: vec!["G19".to_string()],
                },
            ],
        },
        CoreWorkflowDefinition {
            id: "research-analysis".to_string(),
            name: "Research & Cross-Verification".to_string(),
            name_zh: "研究分析工作流".to_string(),
            category: "research".to_string(),
            description: "Evidence gathering -> parallel multi-angle analysis -> independent cross-verification -> decision report.".to_string(),
            description_zh: "信息收集 → 多 Agent 并行分析 → 交叉验证反证 → 决策报告汇总生成。".to_string(),
            collab_mode: CollabMode::ResearchReview,
            scale_preset_ref: "code-review".to_string(),
            governance_gates: vec![
                "G1".to_string(),
                "G9".to_string(),
                "G13".to_string(),
                "G17".to_string(),
            ],
            default_use_worktree: false,
            default_max_concurrency: 2,
            steps: vec![
                CoreWorkflowStep {
                    key: "collect".to_string(),
                    title: "Source & Fact Collection".to_string(),
                    title_zh: "多源信息与证据收集".to_string(),
                    role: "researcher".to_string(),
                    spec_md: "Collect primary source files, benchmarks, metrics, and hard constraints with exact citations.".to_string(),
                    deps: vec![],
                    requires_gate: false,
                    gate_stages: vec!["G1".to_string(), "G9".to_string()],
                },
                CoreWorkflowStep {
                    key: "analyze_tech".to_string(),
                    title: "Technical & Feasibility Analysis".to_string(),
                    title_zh: "技术可行性与架构分析".to_string(),
                    role: "analyst".to_string(),
                    spec_md: "Evaluate technical trade-offs, integration cost, and maintenance burden against collected evidence.".to_string(),
                    deps: vec!["collect".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G13".to_string()],
                },
                CoreWorkflowStep {
                    key: "analyze_risk".to_string(),
                    title: "Risk, Security & Licensing Audit".to_string(),
                    title_zh: "风险、安全与合规分析".to_string(),
                    role: "security".to_string(),
                    spec_md: "Audit licensing boundaries, failure modes, and security risks; flag unsupported assumptions.".to_string(),
                    deps: vec!["collect".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G7".to_string()],
                },
                CoreWorkflowStep {
                    key: "cross_verify".to_string(),
                    title: "Cross-Verification Review".to_string(),
                    title_zh: "交叉验证与反证审查".to_string(),
                    role: "reviewer".to_string(),
                    spec_md: "Cross-check both analysis tracks for contradictions, missing data, or fabricated metrics.".to_string(),
                    deps: vec!["analyze_tech".to_string(), "analyze_risk".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G17".to_string()],
                },
                CoreWorkflowStep {
                    key: "report".to_string(),
                    title: "Synthesize Decision Report".to_string(),
                    title_zh: "汇总生成最终报告".to_string(),
                    role: "coordinator".to_string(),
                    spec_md: "Produce a structured executive decision brief with verified facts, options table, and clear recommendation.".to_string(),
                    deps: vec!["cross_verify".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G12".to_string()],
                },
            ],
        },
        CoreWorkflowDefinition {
            id: "personal-task".to_string(),
            name: "Personal Task Automation".to_string(),
            name_zh: "个人工作流".to_string(),
            category: "personal".to_string(),
            description: "Inbound message triage -> action plan confirmation -> execution -> verified result notification.".to_string(),
            description_zh: "消息接收解析 → Agent 分析建单 → 受控执行 → 结果核验与通知回执。".to_string(),
            collab_mode: CollabMode::Pipeline,
            scale_preset_ref: "rapid-proto".to_string(),
            governance_gates: vec!["G12".to_string(), "G18".to_string()],
            default_use_worktree: false,
            default_max_concurrency: 1,
            steps: vec![
                CoreWorkflowStep {
                    key: "triage".to_string(),
                    title: "Parse Message & Intent".to_string(),
                    title_zh: "消息接收与意图解析".to_string(),
                    role: "coordinator".to_string(),
                    spec_md: "Extract actionable goals, deadlines, required tools, and missing context from the user request.".to_string(),
                    deps: vec![],
                    requires_gate: false,
                    gate_stages: vec!["G12".to_string()],
                },
                CoreWorkflowStep {
                    key: "plan_task".to_string(),
                    title: "Confirm Action Plan".to_string(),
                    title_zh: "任务创建与执行确认".to_string(),
                    role: "planner".to_string(),
                    spec_md: "Outline the exact local tools or external actions to execute and pause for user sign-off.".to_string(),
                    deps: vec!["triage".to_string()],
                    requires_gate: true,
                    gate_stages: vec!["G2".to_string()],
                },
                CoreWorkflowStep {
                    key: "execute".to_string(),
                    title: "Execute Task Actions".to_string(),
                    title_zh: "任务执行".to_string(),
                    role: "executor".to_string(),
                    spec_md: "Execute the confirmed steps cleanly and capture real output artifacts.".to_string(),
                    deps: vec!["plan_task".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G18".to_string()],
                },
                CoreWorkflowStep {
                    key: "notify".to_string(),
                    title: "Verify & Dispatch Notification".to_string(),
                    title_zh: "结果核验与通知推送".to_string(),
                    role: "notifier".to_string(),
                    spec_md: "Verify completion honestly and deliver a concise summary to Desktop HUD, Mobile, or configured IM channel.".to_string(),
                    deps: vec!["execute".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G18".to_string()],
                },
            ],
        },
        CoreWorkflowDefinition {
            id: "multi-device-collab".to_string(),
            name: "Multi-Device Orchestration".to_string(),
            name_zh: "多设备协同工作流".to_string(),
            category: "devices".to_string(),
            description: "Target device capability matching -> cross-device authorization gate -> remote execution -> artifact sync.".to_string(),
            description_zh: "任务派发与设备选型 → 跨设备授权门控 → 远程节点执行 → 结果回收与多端同步。".to_string(),
            collab_mode: CollabMode::ManagerWorker,
            scale_preset_ref: "parallel-exec".to_string(),
            governance_gates: vec![
                "G11".to_string(),
                "G13".to_string(),
                "G18".to_string(),
                "G22".to_string(),
            ],
            default_use_worktree: true,
            default_max_concurrency: 2,
            steps: vec![
                CoreWorkflowStep {
                    key: "select_device".to_string(),
                    title: "Select Target Device & Capability Check".to_string(),
                    title_zh: "设备选择与能力核验".to_string(),
                    role: "dispatcher".to_string(),
                    spec_md: "Inspect paired Mesh hosts (PC/Mobile), verify online connectivity, and bind target execution device.".to_string(),
                    deps: vec![],
                    requires_gate: false,
                    gate_stages: vec!["G13".to_string()],
                },
                CoreWorkflowStep {
                    key: "authorize".to_string(),
                    title: "Cross-Device Security & Approval Gate".to_string(),
                    title_zh: "跨设备安全授权审批".to_string(),
                    role: "security".to_string(),
                    spec_md: "Confirm device identity, workspace scope, and risk tier via monotonic fence approval before remote dispatch.".to_string(),
                    deps: vec!["select_device".to_string()],
                    requires_gate: true,
                    gate_stages: vec!["G11".to_string()],
                },
                CoreWorkflowStep {
                    key: "remote_exec".to_string(),
                    title: "Execute on Target Host".to_string(),
                    title_zh: "远端设备执行".to_string(),
                    role: "worker".to_string(),
                    spec_md: "Run the authorized task on the target device, streaming live logs and heartbeat status back over Mesh.".to_string(),
                    deps: vec!["authorize".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G18".to_string()],
                },
                CoreWorkflowStep {
                    key: "collect_sync".to_string(),
                    title: "Collect Artifacts & Sync State".to_string(),
                    title_zh: "产物回收与状态同步".to_string(),
                    role: "verifier".to_string(),
                    spec_md: "Collect remote output artifacts, verify clean worktree hygiene, and broadcast synchronized state across devices.".to_string(),
                    deps: vec!["remote_exec".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G22".to_string()],
                },
            ],
        },
        CoreWorkflowDefinition {
            id: "agent-governance".to_string(),
            name: "Agent Governance & Audit".to_string(),
            name_zh: "Agent 治理审计工作流".to_string(),
            category: "governance".to_string(),
            description: "Permission boundary check -> parallel tool & security audit -> evidence ledger verification -> gated sign-off.".to_string(),
            description_zh: "权限边界与前置检查 → 并行工具拦截与安全扫描 → 证据链核验 → 人工治理放行。".to_string(),
            collab_mode: CollabMode::HumanInTheLoop,
            scale_preset_ref: "security-audit".to_string(),
            governance_gates: vec![
                "G7".to_string(),
                "G11".to_string(),
                "G16".to_string(),
                "G18".to_string(),
                "G20".to_string(),
            ],
            default_use_worktree: false,
            default_max_concurrency: 2,
            steps: vec![
                CoreWorkflowStep {
                    key: "preflight_policy".to_string(),
                    title: "Permission & Pre-Execution Policy Check".to_string(),
                    title_zh: "权限边界与执行前门禁检查".to_string(),
                    role: "auditor".to_string(),
                    spec_md: "Validate active 4-tier MCP permission ceiling, workspace roots, and SCALE gate profile before execution.".to_string(),
                    deps: vec![],
                    requires_gate: false,
                    gate_stages: vec!["G11".to_string(), "G16".to_string()],
                },
                CoreWorkflowStep {
                    key: "tool_audit".to_string(),
                    title: "Tool Interception & Invocation Audit".to_string(),
                    title_zh: "工具调用与拦截审计".to_string(),
                    role: "reviewer".to_string(),
                    spec_md: "Review gateway tool invocation logs, verify no unapproved mutations occurred, and inspect fence audit trails.".to_string(),
                    deps: vec!["preflight_policy".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G11".to_string(), "G18".to_string()],
                },
                CoreWorkflowStep {
                    key: "security_scan".to_string(),
                    title: "Secrets, Compliance & Supply-Chain Scan".to_string(),
                    title_zh: "密钥安全与依赖合规扫描".to_string(),
                    role: "security".to_string(),
                    spec_md: "Scan for leaked tokens, AGPL clean-room violations, and dependency/security blockers (SCALE G7/G20).".to_string(),
                    deps: vec!["preflight_policy".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G7".to_string(), "G20".to_string()],
                },
                CoreWorkflowStep {
                    key: "evidence_verify".to_string(),
                    title: "Evidence Ledger Consolidation".to_string(),
                    title_zh: "证据链归档与执行后验证".to_string(),
                    role: "verifier".to_string(),
                    spec_md: "Cross-check SCALE preflight results, test exit codes, and runtime evidence records for zero false claims.".to_string(),
                    deps: vec!["tool_audit".to_string(), "security_scan".to_string()],
                    requires_gate: false,
                    gate_stages: vec!["G18".to_string()],
                },
                CoreWorkflowStep {
                    key: "signoff".to_string(),
                    title: "Human Governance Sign-Off".to_string(),
                    title_zh: "人工治理签署放行".to_string(),
                    role: "coordinator".to_string(),
                    spec_md: "Present consolidated audit evidence and wait for explicit human approval before marking governance clear.".to_string(),
                    deps: vec!["evidence_verify".to_string()],
                    requires_gate: true,
                    gate_stages: vec!["G19".to_string()],
                },
            ],
        },
    ]
}

pub fn find_core_workflow(id: &str) -> Option<CoreWorkflowDefinition> {
    let needle = id.trim();
    builtin_core_workflows()
        .into_iter()
        .find(|wf| wf.id.eq_ignore_ascii_case(needle))
}

fn clean_windows_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    path
}

/// Discovers an available SCALE Engine CLI without hard-coupling MapleOS startup to it.
pub fn resolve_scale_cli() -> Option<ResolvedScaleCli> {
    // 1. Explicit env override
    if let Ok(raw) = std::env::var("SCALE_ENGINE_CLI_PATH") {
        let p = clean_windows_verbatim(PathBuf::from(raw.trim()));
        if p.is_file() {
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("js") || e.eq_ignore_ascii_case("mjs"))
            {
                if let Some(node) = resolve_cli_binary("node") {
                    return Some(ResolvedScaleCli::NodeScript { node, script: p });
                }
            } else {
                return Some(ResolvedScaleCli::Binary(p));
            }
        }
    }

    // 2. Built local sibling `scale-engine/dist/api/cli.js` (direct Node invocation avoids Windows .cmd shim issues)
    if let Some(node) = resolve_cli_binary("node") {
        let mut candidates = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("..").join("scale-engine").join("dist").join("api").join("cli.js"));
            candidates.push(
                cwd.join("..")
                    .join("..")
                    .join("scale-engine")
                    .join("dist")
                    .join("api")
                    .join("cli.js"),
            );
        }
        #[cfg(windows)]
        {
            candidates.push(PathBuf::from(r"E:\project\scale-engine\dist\api\cli.js"));
        }
        for script in candidates {
            if script.is_file() {
                let canon = clean_windows_verbatim(fs::canonicalize(&script).unwrap_or(script));
                return Some(ResolvedScaleCli::NodeScript { node, script: canon });
            }
        }
    }

    // 3. Installed `scale` binary on PATH (on Windows prefer `.cmd`/`.exe` over extensionless npm bash shim)
    #[cfg(windows)]
    {
        if let Some(cmd_bin) = resolve_cli_binary("scale.cmd").or_else(|| resolve_cli_binary("scale.exe")) {
            return Some(ResolvedScaleCli::Binary(cmd_bin));
        }
    }
    if let Some(bin) = resolve_cli_binary("scale") {
        return Some(ResolvedScaleCli::Binary(bin));
    }

    None
}

async fn run_scale_cli_json(
    cli: &ResolvedScaleCli,
    args: &[&str],
    cwd: Option<&Path>,
    scale_dir_env: Option<&Path>,
    timeout_secs: u64,
) -> Result<(bool, Value, String), String> {
    let mut cmd = match cli {
        ResolvedScaleCli::Binary(bin) => {
            #[cfg(windows)]
            let is_batch = bin
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
            #[cfg(not(windows))]
            let is_batch = false;

            if is_batch {
                let mut c = Command::new("cmd");
                c.arg("/C").arg(bin).args(args);
                c
            } else {
                let mut c = Command::new(bin);
                c.args(args);
                c
            }
        }
        ResolvedScaleCli::NodeScript { node, script } => {
            let mut c = Command::new(node);
            c.arg(script).args(args);
            c
        }
    };

    if let Some(dir) = cwd.filter(|p| p.is_dir()) {
        cmd.current_dir(dir);
    }
    if let Some(sd) = scale_dir_env {
        cmd.env("SCALE_DIR", sd);
    }
    cmd.env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output())
        .await
        .map_err(|_| format!("SCALE CLI timed out after {timeout_secs}s"))?
        .map_err(|e| format!("Failed spawning SCALE CLI: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if let Ok(parsed) = serde_json::from_str::<Value>(&stdout) {
        return Ok((output.status.success(), parsed, stderr));
    }

    // Fallback: locate the first JSON object/array boundary in stdout if CLI emitted a preamble line
    if let Some(idx) = stdout.find(['{', '[']) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&stdout[idx..]) {
            return Ok((output.status.success(), parsed, stderr));
        }
    }

    if !output.status.success() {
        return Err(if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("SCALE CLI exited with code {:?}", output.status.code())
        });
    }

    Ok((true, json!({ "raw": stdout }), stderr))
}

pub async fn probe_scale_status() -> ScaleAdapterStatus {
    let now = now_ms();
    let Some(cli) = resolve_scale_cli() else {
        return ScaleAdapterStatus {
            at: now,
            available: false,
            invocation_kind: "unavailable".to_string(),
            cli_path: None,
            version: None,
            commit: None,
            preset_count: None,
            error: Some(
                "SCALE Engine CLI not found on PATH or SCALE_ENGINE_CLI_PATH (native MapleOS workflow DAG remains fully available)"
                    .to_string(),
            ),
        };
    };

    let cli_path = cli.display_path();
    let kind = cli.kind_str().to_string();

    let version_res = run_scale_cli_json(&cli, &["version", "--json"], None, None, 10).await;
    let (version, commit, version_err) = match version_res {
        Ok((_, val, _)) => (
            val.get("package")
                .and_then(|p| p.get("version"))
                .and_then(|v| v.as_str())
                .map(str::to_string),
            val.get("source")
                .and_then(|s| s.get("commit"))
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(12).collect()),
            None,
        ),
        Err(e) => (None, None, Some(e)),
    };

    let preset_count = match run_scale_cli_json(&cli, &["workflow", "list", "--json"], None, None, 10).await {
        Ok((_, val, _)) => val
            .get("count")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
            .or_else(|| val.get("presets").and_then(|v| v.as_array()).map(|a| a.len())),
        Err(_) => None,
    };

    ScaleAdapterStatus {
        at: now,
        available: version_err.is_none(),
        invocation_kind: kind,
        cli_path: Some(cli_path),
        version,
        commit,
        preset_count,
        error: version_err,
    }
}

pub async fn fetch_scale_presets() -> Result<Value, String> {
    let cli = resolve_scale_cli().ok_or_else(|| "SCALE Engine CLI unavailable".to_string())?;
    let (_, val, _) = run_scale_cli_json(&cli, &["workflow", "list", "--json"], None, None, 12).await?;
    Ok(val)
}

pub async fn inspect_scale_gates(project_dir: &Path, profile: Option<&str>) -> Result<Value, String> {
    let cli = resolve_scale_cli().ok_or_else(|| "SCALE Engine CLI unavailable".to_string())?;
    if !project_dir.is_dir() {
        return Err(format!("project directory does not exist: {}", project_dir.display()));
    }
    let dir_str = project_dir.to_string_lossy().to_string();
    let mut args = vec!["gates", "status", "--dir", &dir_str, "--json"];
    if let Some(p) = profile.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--profile");
        args.push(p);
    }
    let (_, val, _) = run_scale_cli_json(&cli, &args, Some(project_dir), None, 15).await?;
    Ok(val)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScalePreflightRequest {
    pub project_dir: String,
    #[serde(default)]
    pub preflight_profile: Option<String>,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub workflow_id: Option<String>,
    #[serde(default)]
    pub build_cmd: Option<String>,
    #[serde(default)]
    pub lint_cmd: Option<String>,
    #[serde(default)]
    pub test_cmd: Option<String>,
}

pub async fn run_scale_preflight(
    state: &AppState,
    req: ScalePreflightRequest,
) -> Result<(bool, Value, WorkflowEvidenceRecord), String> {
    let cli = resolve_scale_cli().ok_or_else(|| "SCALE Engine CLI unavailable".to_string())?;
    let project_dir = PathBuf::from(req.project_dir.trim());
    if !project_dir.is_dir() {
        return Err(format!(
            "project directory does not exist: {}",
            project_dir.display()
        ));
    }

    let profile = match req
        .preflight_profile
        .as_deref()
        .map(str::trim)
        .unwrap_or("quick")
        .to_ascii_lowercase()
        .as_str()
    {
        "fast-lane" => "fast-lane",
        "full" => "full",
        "ci" => "ci",
        _ => "quick",
    };

    let dir_str = project_dir.to_string_lossy().to_string();
    let mut args: Vec<String> = vec![
        "preflight".to_string(),
        "--dir".to_string(),
        dir_str,
        "--preflight-profile".to_string(),
        profile.to_string(),
        "--json".to_string(),
    ];
    if let Some(cmd) = req.build_cmd.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--build-cmd".to_string());
        args.push(cmd.to_string());
    }
    if let Some(cmd) = req.lint_cmd.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--lint-cmd".to_string());
        args.push(cmd.to_string());
    }
    if let Some(cmd) = req.test_cmd.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--test-cmd".to_string());
        args.push(cmd.to_string());
    }

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let scale_dir = project_dir.join(".scale");
    let (exit_ok, payload, stderr) =
        run_scale_cli_json(&cli, &arg_refs, Some(&project_dir), Some(&scale_dir), 120).await?;

    let passed = payload
        .get("passed")
        .and_then(|v| v.as_bool())
        .or_else(|| payload.get("ok").and_then(|v| v.as_bool()))
        .unwrap_or(exit_ok);

    let summary = format!(
        "SCALE preflight ({profile}) on `{}`: {}",
        project_dir.display(),
        if passed { "PASSED" } else { "FAILED" }
    );
    let details_json = serde_json::to_string(&json!({
        "profile": profile,
        "projectDir": project_dir.to_string_lossy(),
        "result": payload,
        "stderr": stderr,
    }))
    .ok();

    let evidence = WorkflowEvidenceRecord {
        id: format!("ev_scale_{}", Uuid::new_v4().simple()),
        run_id: req.run_id.filter(|s| !s.trim().is_empty()),
        workflow_id: req.workflow_id.filter(|s| !s.trim().is_empty()),
        source: "scale-engine".to_string(),
        gate: format!("preflight:{profile}"),
        status: if passed { "passed" } else { "failed" }.to_string(),
        passed,
        summary,
        details_json,
        created_at: now_ms(),
    };
    let _ = state.storage.insert_workflow_evidence(&evidence);
    if let Some(ref rid) = evidence.run_id {
        let _ = sync_workflow_run_gate_counters(state, rid);
    }
    state.event_bus.publish_with_meta(
        "workflows",
        Some(&evidence.id),
        json!({ "action": "preflight-completed", "evidence": evidence }),
        None,
    );

    Ok((passed, payload, evidence))
}

/// Reads persisted `.scale/evidence/*.json` files from a project directory (read-only).
pub fn read_project_scale_evidence(project_dir: &Path, limit: usize) -> Vec<WorkflowEvidenceRecord> {
    let ev_dir = project_dir.join(".scale").join("evidence");
    let Ok(rd) = fs::read_dir(&ev_dir) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("scale-ev")
                    .to_string()
            });
        let gate = val
            .get("gate")
            .and_then(|v| v.as_str())
            .unwrap_or("scale")
            .to_string();
        let status = val
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("recorded")
            .to_string();
        let passed = val.get("passed").and_then(|v| v.as_bool()).unwrap_or(false);
        let summary = val
            .get("evidence")
            .and_then(|v| v.as_str())
            .unwrap_or("SCALE gate evidence")
            .to_string();
        let created_at = val
            .get("createdAt")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        records.push(WorkflowEvidenceRecord {
            id,
            run_id: None,
            workflow_id: None,
            source: "scale-disk".to_string(),
            gate,
            status,
            passed,
            summary,
            details_json: Some(raw),
            created_at,
        });
    }
    records.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    records.truncate(limit.clamp(1, 200));
    records
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchWorkflowRequest {
    pub workflow_id: String,
    pub objective: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub default_runtime: Option<String>,
    #[serde(default)]
    pub default_provider_id: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub use_worktree: Option<bool>,
    #[serde(default)]
    pub auto_start: Option<bool>,
    #[serde(default)]
    pub run_scale_gate_check: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchWorkflowOutcome {
    pub ok: bool,
    pub workflow: CoreWorkflowDefinition,
    pub snapshot: RunSnapshot,
    pub evidence: WorkflowEvidenceRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_gate_summary: Option<Value>,
}

/// Launches one of the 5 built-in MapleOS workflows into a real `magpie-orchestrator` DAG run,
/// records initial governance evidence, and optionally triggers execution.
pub async fn launch_builtin_workflow(
    state: &AppState,
    req: LaunchWorkflowRequest,
) -> Result<LaunchWorkflowOutcome, String> {
    let workflow = find_core_workflow(&req.workflow_id)
        .ok_or_else(|| format!("UNKNOWN_WORKFLOW: `{}`", req.workflow_id))?;
    let objective = req.objective.trim();
    if objective.is_empty() {
        return Err("objective must not be empty".to_string());
    }

    let project_id = req
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");

    let project_dir = state
        .storage
        .get_project(project_id)
        .ok()
        .flatten()
        .map(|p| PathBuf::from(p.root_path))
        .filter(|p| p.is_dir());

    let scale_gate_summary = if req.run_scale_gate_check.unwrap_or(true) {
        if let Some(ref dir) = project_dir {
            match inspect_scale_gates(dir, None).await {
                Ok(report) => Some(json!({
                    "checked": true,
                    "verificationProfile": report.get("verificationProfile"),
                    "summary": report.get("summary"),
                    "warningsCount": report.get("warnings").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                })),
                Err(reason) => Some(json!({
                    "checked": false,
                    "reason": reason,
                })),
            }
        } else {
            None
        }
    } else {
        None
    };

    let tasks: Vec<NewTaskInput> = workflow
        .steps
        .iter()
        .map(|step| NewTaskInput {
            key: Some(step.key.clone()),
            parent_task_id: None,
            title: format!("{} ({})", step.title_zh, step.title),
            spec_md: if step.gate_stages.is_empty() {
                step.spec_md.clone()
            } else {
                format!(
                    "{}\n\n[SCALE Governance Gates: {}]",
                    step.spec_md,
                    step.gate_stages.join(", ")
                )
            },
            role: step.role.clone(),
            deps: step.deps.clone(),
            runtime_id: None,
            provider_id: None,
            model: None,
            requires_gate: step.requires_gate,
        })
        .collect();

    let run_objective = format!("[{}] {}", workflow.name_zh, objective);
    let default_runtime = req
        .default_runtime
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("llm");
    let use_worktree = req.use_worktree.unwrap_or(workflow.default_use_worktree);

    let snapshot = state.orchestrator.create_run_with_options(
        project_id,
        &run_objective,
        workflow.collab_mode,
        workflow.default_max_concurrency,
        MAX_ALLOWED_DEPTH,
        use_worktree,
        default_runtime,
        req.default_provider_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        req.default_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        16,
        tasks,
    )?;

    let now = now_ms();
    let run_record = WorkflowRunRecord {
        run_id: snapshot.run.id.clone(),
        workflow_id: workflow.id.clone(),
        workflow_name: workflow.name_zh.clone(),
        project_id: project_id.to_string(),
        objective: objective.to_string(),
        required_gates: workflow.governance_gates.clone(),
        status: "running".to_string(),
        current_stage_key: workflow.steps.first().map(|s| s.key.clone()),
        evidence_passed_count: 0,
        evidence_total_count: workflow.governance_gates.len(),
        created_at: now,
        updated_at: now,
        completed_at: None,
    };
    let _ = state.storage.upsert_workflow_run(&run_record);

    let evidence = WorkflowEvidenceRecord {
        id: format!("ev_wf_{}", Uuid::new_v4().simple()),
        run_id: Some(snapshot.run.id.clone()),
        workflow_id: Some(workflow.id.clone()),
        source: "maple-workflow".to_string(),
        gate: "workflow:launch-precheck".to_string(),
        status: "passed".to_string(),
        passed: true,
        summary: format!(
            "Launched `{}` ({} tasks, gates: {})",
            workflow.id,
            snapshot.tasks.len(),
            workflow.governance_gates.join(",")
        ),
        details_json: serde_json::to_string(&json!({
            "workflowId": workflow.id,
            "scalePresetRef": workflow.scale_preset_ref,
            "governanceGates": workflow.governance_gates,
            "scaleGateSummary": scale_gate_summary,
        }))
        .ok(),
        created_at: now,
    };
    let _ = state.storage.insert_workflow_evidence(&evidence);

    state.event_bus.publish_with_meta(
        "collab",
        Some(&snapshot.run.id),
        json!({ "action": "run-created", "runId": snapshot.run.id, "snapshot": snapshot }),
        None,
    );
    state.event_bus.publish_with_meta(
        "workflows",
        Some(&snapshot.run.id),
        json!({
            "action": "workflow-launched",
            "workflowId": workflow.id,
            "runId": snapshot.run.id,
            "evidence": evidence,
        }),
        None,
    );

    if req.auto_start.unwrap_or(false) {
        trigger_run_execution(state.clone(), snapshot.run.id.clone());
    }

    Ok(LaunchWorkflowOutcome {
        ok: true,
        workflow,
        snapshot,
        evidence,
        scale_gate_summary,
    })
}

// --- MVP-3: Deterministic SCALE Evidence Gate Evaluation & Enforced Stage Progression ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GateCheckItem {
    pub gate: String,
    /// `"passed" | "failed" | "missing"`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_evidence_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGateVerification {
    pub run_id: String,
    pub workflow_id: String,
    pub all_passed: bool,
    pub passed_gates: Vec<String>,
    pub failed_gates: Vec<String>,
    pub missing_gates: Vec<String>,
    pub pending_decision_gates: usize,
    pub items: Vec<GateCheckItem>,
}

/// Pure deterministic evaluator: for each required gate, checks the newest evidence entry
/// (records must be supplied newest-first, matching `Storage::list_workflow_evidence`).
/// A newer failing record overrides an earlier pass; a newer passing record recovers an earlier fail.
pub fn evaluate_gate_evidence_matrix(
    run_id: &str,
    workflow_id: &str,
    required_gates: &[String],
    evidence_newest_first: &[WorkflowEvidenceRecord],
    pending_decision_gates: usize,
) -> WorkflowGateVerification {
    let mut passed_gates = Vec::new();
    let mut failed_gates = Vec::new();
    let mut missing_gates = Vec::new();
    let mut items = Vec::with_capacity(required_gates.len());

    for gate in required_gates {
        let gate_norm = gate.trim();
        let latest = evidence_newest_first.iter().find(|ev| {
            ev.gate.trim().eq_ignore_ascii_case(gate_norm)
                || ev
                    .gate
                    .trim()
                    .to_ascii_uppercase()
                    .starts_with(&format!("{}:", gate_norm.to_ascii_uppercase()))
        });
        match latest {
            Some(ev) if ev.passed => {
                passed_gates.push(gate_norm.to_string());
                items.push(GateCheckItem {
                    gate: gate_norm.to_string(),
                    status: "passed".to_string(),
                    latest_evidence_id: Some(ev.id.clone()),
                    summary: Some(ev.summary.clone()),
                    updated_at: Some(ev.created_at),
                });
            }
            Some(ev) => {
                failed_gates.push(gate_norm.to_string());
                items.push(GateCheckItem {
                    gate: gate_norm.to_string(),
                    status: "failed".to_string(),
                    latest_evidence_id: Some(ev.id.clone()),
                    summary: Some(ev.summary.clone()),
                    updated_at: Some(ev.created_at),
                });
            }
            None => {
                missing_gates.push(gate_norm.to_string());
                items.push(GateCheckItem {
                    gate: gate_norm.to_string(),
                    status: "missing".to_string(),
                    latest_evidence_id: None,
                    summary: None,
                    updated_at: None,
                });
            }
        }
    }

    let all_passed = failed_gates.is_empty() && missing_gates.is_empty() && pending_decision_gates == 0;
    WorkflowGateVerification {
        run_id: run_id.to_string(),
        workflow_id: workflow_id.to_string(),
        all_passed,
        passed_gates,
        failed_gates,
        missing_gates,
        pending_decision_gates,
        items,
    }
}

/// Evaluates all SCALE evidence gates for a persisted workflow run and updates its SQLite counters.
pub fn verify_workflow_run_gates(
    state: &AppState,
    run_id: &str,
) -> Result<(WorkflowRunRecord, WorkflowGateVerification), String> {
    let mut run = state
        .storage
        .get_workflow_run(run_id)?
        .ok_or_else(|| format!("WORKFLOW_RUN_NOT_FOUND: `{run_id}`"))?;
    let evidence = state.storage.list_workflow_evidence(Some(run_id), 200)?;
    let pending_decision_gates = state
        .orchestrator
        .get_snapshot(run_id)
        .map(|snap| snap.gates.iter().filter(|g| g.status == "pending").count())
        .unwrap_or(0);

    let verification = evaluate_gate_evidence_matrix(
        &run.run_id,
        &run.workflow_id,
        &run.required_gates,
        &evidence,
        pending_decision_gates,
    );

    let next_status = if matches!(run.status.as_str(), "completed" | "failed" | "cancelled") {
        run.status.clone()
    } else if !verification.failed_gates.is_empty() || pending_decision_gates > 0 {
        "awaiting_gates".to_string()
    } else {
        "running".to_string()
    };

    let _ = state.storage.update_workflow_run_progress(
        &run.run_id,
        &next_status,
        None,
        verification.passed_gates.len(),
        run.required_gates.len(),
        run.completed_at,
    );
    run.status = next_status;
    run.evidence_passed_count = verification.passed_gates.len();
    run.evidence_total_count = run.required_gates.len();
    run.updated_at = now_ms();

    Ok((run, verification))
}

/// Lightweight counter sync called whenever a new `WorkflowEvidenceRecord` is recorded for a `run_id`.
pub fn sync_workflow_run_gate_counters(state: &AppState, run_id: &str) -> Result<(), String> {
    if state.storage.get_workflow_run(run_id)?.is_some() {
        let _ = verify_workflow_run_gates(state, run_id)?;
    }
    Ok(())
}

#[derive(Debug)]
pub enum AdvanceWorkflowError {
    NotFound(String),
    BadRequest(String),
    EvidenceGateBlocked {
        message: String,
        verification: Box<WorkflowGateVerification>,
    },
    Internal(String),
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AdvanceWorkflowRequest {
    #[serde(default)]
    pub target_status: Option<String>,
    #[serde(default)]
    pub stage_key: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Advances or completes a persistent workflow run, strictly blocking completion unless
/// every required SCALE gate has passing evidence and zero pending human decision gates exist.
pub fn advance_workflow_run(
    state: &AppState,
    run_id: &str,
    req: AdvanceWorkflowRequest,
) -> Result<(WorkflowRunRecord, WorkflowGateVerification, Option<WorkflowEvidenceRecord>), AdvanceWorkflowError> {
    let (mut run, verification) = verify_workflow_run_gates(state, run_id).map_err(|e| {
        if e.starts_with("WORKFLOW_RUN_NOT_FOUND") {
            AdvanceWorkflowError::NotFound(e)
        } else {
            AdvanceWorkflowError::Internal(e)
        }
    })?;

    let target = req
        .target_status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("completed")
        .to_ascii_lowercase();

    match target.as_str() {
        "completed" | "accepted" => {
            if !verification.all_passed {
                return Err(AdvanceWorkflowError::EvidenceGateBlocked {
                    message: format!(
                        "Cannot complete workflow `{}`: missing=[{}], failed=[{}], pendingDecisionGates={}",
                        run.workflow_id,
                        verification.missing_gates.join(","),
                        verification.failed_gates.join(","),
                        verification.pending_decision_gates
                    ),
                    verification: Box::new(verification),
                });
            }
            let now = now_ms();
            let _ = state.storage.update_workflow_run_progress(
                &run.run_id,
                "completed",
                req.stage_key.as_deref(),
                verification.passed_gates.len(),
                run.required_gates.len(),
                Some(now),
            );
            let _ = state.orchestrator.set_run_status(&run.run_id, "completed");

            let acceptance_ev = WorkflowEvidenceRecord {
                id: format!("ev_accept_{}", Uuid::new_v4().simple()),
                run_id: Some(run.run_id.clone()),
                workflow_id: Some(run.workflow_id.clone()),
                source: "maple-workflow-gate".to_string(),
                gate: "workflow:acceptance-verified".to_string(),
                status: "passed".to_string(),
                passed: true,
                summary: req
                    .note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!(
                            "All {} SCALE gates verified for `{}`",
                            verification.passed_gates.len(),
                            run.workflow_id
                        )
                    }),
                details_json: serde_json::to_string(&verification).ok(),
                created_at: now,
            };
            let _ = state.storage.insert_workflow_evidence(&acceptance_ev);

            run.status = "completed".to_string();
            run.completed_at = Some(now);
            run.updated_at = now;
            if let Some(sk) = req.stage_key {
                run.current_stage_key = Some(sk);
            }
            state.event_bus.publish_with_meta(
                "workflows",
                Some(&run.run_id),
                json!({
                    "action": "workflow-completed",
                    "run": run,
                    "verification": verification,
                }),
                None,
            );
            Ok((run, verification, Some(acceptance_ev)))
        }
        "running" | "awaiting_gates" => {
            let stage_key = req
                .stage_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let _ = state.storage.update_workflow_run_progress(
                &run.run_id,
                &target,
                stage_key,
                verification.passed_gates.len(),
                run.required_gates.len(),
                None,
            );
            run.status = target;
            if let Some(sk) = stage_key {
                run.current_stage_key = Some(sk.to_string());
            }
            run.updated_at = now_ms();
            state.event_bus.publish_with_meta(
                "workflows",
                Some(&run.run_id),
                json!({ "action": "workflow-updated", "run": run }),
                None,
            );
            Ok((run, verification, None))
        }
        "cancelled" | "failed" => {
            let now = now_ms();
            let _ = state.storage.update_workflow_run_progress(
                &run.run_id,
                &target,
                req.stage_key.as_deref(),
                verification.passed_gates.len(),
                run.required_gates.len(),
                Some(now),
            );
            let _ = state.orchestrator.set_run_status(&run.run_id, &target);
            run.status = target.clone();
            run.completed_at = Some(now);
            run.updated_at = now;
            state.event_bus.publish_with_meta(
                "workflows",
                Some(&run.run_id),
                json!({ "action": "workflow-halted", "status": target, "run": run }),
                None,
            );
            Ok((run, verification, None))
        }
        other => Err(AdvanceWorkflowError::BadRequest(format!(
            "invalid targetStatus `{other}` (expected completed|running|awaiting_gates|cancelled|failed)"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_orchestrator::validate_dag_and_depths;

    #[test]
    fn all_five_builtin_workflows_have_valid_acyclic_dags_within_max_depth() {
        let workflows = builtin_core_workflows();
        assert_eq!(workflows.len(), 5);
        let expected_ids = [
            "software-delivery",
            "research-analysis",
            "personal-task",
            "multi-device-collab",
            "agent-governance",
        ];
        for id in expected_ids {
            let wf = workflows
                .iter()
                .find(|w| w.id == id)
                .unwrap_or_else(|| panic!("missing builtin workflow `{id}`"));
            assert!(!wf.steps.is_empty());
            assert!(!wf.governance_gates.is_empty());

            let nodes: Vec<(String, Option<String>, Vec<String>)> = wf
                .steps
                .iter()
                .map(|step| (step.key.clone(), None, step.deps.clone()))
                .collect();
            let depths = validate_dag_and_depths(&nodes, MAX_ALLOWED_DEPTH)
                .unwrap_or_else(|e| panic!("workflow `{id}` failed DAG validation: {e}"));
            assert_eq!(depths.len(), wf.steps.len());
            for (k, d) in depths {
                assert!(
                    d <= MAX_ALLOWED_DEPTH,
                    "workflow `{id}` step `{k}` exceeded max depth {MAX_ALLOWED_DEPTH}: {d}"
                );
            }
        }
    }

    #[test]
    fn evaluate_gate_evidence_matrix_honors_latest_verdict_and_missing_gates() {
        let req = vec!["G1".to_string(), "G5".to_string(), "G19".to_string()];
        let mk = |id: &str, gate: &str, passed: bool, ts: u64| WorkflowEvidenceRecord {
            id: id.to_string(),
            run_id: Some("run_1".to_string()),
            workflow_id: Some("software-delivery".to_string()),
            source: "test".to_string(),
            gate: gate.to_string(),
            status: if passed { "passed" } else { "failed" }.to_string(),
            passed,
            summary: format!("{gate} -> {passed}"),
            details_json: None,
            created_at: ts,
        };

        // Newest-first: G5 failed at t=200 after passing at t=100; G19 missing
        let evs = vec![
            mk("ev_3", "G5", false, 200),
            mk("ev_2", "G5", true, 100),
            mk("ev_1", "G1", true, 90),
        ];
        let v1 = evaluate_gate_evidence_matrix("run_1", "software-delivery", &req, &evs, 0);
        assert!(!v1.all_passed);
        assert_eq!(v1.passed_gates, vec!["G1".to_string()]);
        assert_eq!(v1.failed_gates, vec!["G5".to_string()]);
        assert_eq!(v1.missing_gates, vec!["G19".to_string()]);

        // Recover G5 at t=300 and pass G19 at t=310 -> allPassed = true only when pending_decision_gates == 0
        let evs2 = vec![
            mk("ev_5", "G19:acceptance", true, 310),
            mk("ev_4", "G5", true, 300),
            mk("ev_3", "G5", false, 200),
            mk("ev_1", "G1", true, 90),
        ];
        let v_blocked_gate = evaluate_gate_evidence_matrix("run_1", "software-delivery", &req, &evs2, 1);
        assert!(!v_blocked_gate.all_passed);

        let v_ok = evaluate_gate_evidence_matrix("run_1", "software-delivery", &req, &evs2, 0);
        assert!(v_ok.all_passed);
        assert_eq!(v_ok.passed_gates.len(), 3);
    }
}
