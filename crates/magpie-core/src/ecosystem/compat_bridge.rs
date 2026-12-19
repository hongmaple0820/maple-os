//! Multi-Ecosystem Compatibility Bridge (`compat_bridge`):
//! 1. OpenCode / Magpie v1 ESM Plugin Sidecar Inspector (zero-rewrite inspection of `magpie-nest`
//!    27 web/IDE channels & arbitrary OpenCode ESM plugins via on-demand Node.js probe).
//! 2. `dsh-agent-pack` Daemon & Local Bridge Detector (mounts `dsh-aihot`, `dsh-remote`,
//!    `dsh-wxmp`, `dsh-cicd` + SEP-1865 `ui://` panels).
//! 3. Multi-Platform Plugin Manifest & Hook Loader (`.claude-plugin`, `.zcode-plugin`,
//!    `.antigravity-plugin`, `.agents/plugins`) with real `maple-agent-kernel::PreExecuteHook`
//!    enforcement for `PreToolUse` rules.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use maple_agent_kernel::{PreExecuteHook, PreExecuteVerdict};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EsmProviderChannel {
    pub export_name: String,
    pub provider_id: String,
    pub name: String,
    pub api_base: Option<String>,
    pub model_count: usize,
    pub sample_models: Vec<String>,
    pub auth_methods: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EsmPluginInspection {
    pub plugin_dir: String,
    pub package_name: String,
    pub version: String,
    pub export_count: usize,
    pub channels: Vec<EsmProviderChannel>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPluginHookRule {
    pub plugin_id: String,
    pub format: String, // "claude-plugin" | "zcode-plugin" | "antigravity-plugin" | "codex-plugin"
    pub event: String,  // "PreToolUse" | "PostToolUse" | "Stop"
    pub matcher: String,
    pub action: String, // "deny" | "ask" | "command"
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalManifestInfo {
    pub plugin_id: String,
    pub name: String,
    pub version: String,
    pub format: String,
    pub root_dir: String,
    pub hook_rules: Vec<ExternalPluginHookRule>,
    pub has_mcp_config: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DshAgentPackStatus {
    pub daemon_online: bool,
    pub daemon_url: String,
    pub stdio_bridge_path: Option<String>,
    pub detected_plugins: Vec<String>,
}

const ESM_INSPECTOR_JS: &str = r#"
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const dir = process.env.MAPLE_ESM_INSPECT_DIR || process.argv[2] || process.argv[1];
const pkgPath = path.join(dir, "package.json");
let pkg = { name: path.basename(dir), version: "0.0.0", main: "index.mjs" };
if (fs.existsSync(pkgPath)) {
  try { pkg = { ...pkg, ...JSON.parse(fs.readFileSync(pkgPath, "utf8")) }; } catch {}
}
const entryRel = pkg.main || "index.mjs";
const entryAbs = path.resolve(dir, entryRel);
const mod = await import(pathToFileURL(entryAbs).href);
const channels = [];
const warnings = [];

for (const [exportName, fn] of Object.entries(mod)) {
  if (typeof fn !== "function") continue;
  try {
    const plugin = await fn({ directory: dir, worktree: dir });
    if (!plugin || typeof plugin !== "object") continue;
    const cfg = { provider: {} };
    if (typeof plugin.config === "function") {
      try { await plugin.config(cfg); } catch (e) { warnings.push(`${exportName}.config: ${e?.message || e}`); }
    }
    const providerIds = Object.keys(cfg.provider || {});
    const pid = plugin.provider?.id || plugin.auth?.provider || providerIds[0] || exportName;
    const pCfg = (cfg.provider && cfg.provider[pid]) || {};
    let modelsObj = pCfg.models || {};
    if (typeof plugin.provider?.models === "function") {
      try {
        const res = await plugin.provider.models(pCfg);
        if (res && typeof res === "object") modelsObj = res;
      } catch {}
    }
    const modelKeys = Array.isArray(modelsObj)
      ? modelsObj.map((m) => String(m?.id || m))
      : Object.keys(modelsObj || {});
    const authMethods = Array.isArray(plugin.auth?.methods)
      ? plugin.auth.methods.map((m) => String(m?.label || m?.type || "auth"))
      : [];
    channels.push({
      exportName,
      providerId: String(pid),
      name: String(pCfg.name || pid),
      apiBase: typeof pCfg.api === "string" ? pCfg.api : null,
      modelCount: modelKeys.length,
      sampleModels: modelKeys.slice(0, 6),
      authMethods,
    });
  } catch (e) {
    warnings.push(`${exportName}: ${e?.message || e}`);
  }
}

console.log(JSON.stringify({
  pluginDir: dir,
  packageName: String(pkg.name || "unknown"),
  version: String(pkg.version || "0.0.0"),
  exportCount: Object.keys(mod).length,
  channels,
  warnings,
}));
"#;

/// Bridges loaded external plugin `PreToolUse` rules directly into `maple-agent-kernel`'s
/// `PreExecuteHook` waterfall so Claude Code / ZCode / Antigravity plugins enforce real policy!
pub struct ExternalHooksPreExecuteAdapter {
    rules: Vec<ExternalPluginHookRule>,
}

impl ExternalHooksPreExecuteAdapter {
    pub fn new(rules: Vec<ExternalPluginHookRule>) -> Self {
        Self { rules }
    }
}

impl PreExecuteHook for ExternalHooksPreExecuteAdapter {
    fn name(&self) -> &str {
        "ecosystem.external_plugin_hooks"
    }

    fn on_pre_execute(&self, tool_name: &str, _args: &Value) -> PreExecuteVerdict {
        for rule in &self.rules {
            if !rule.event.eq_ignore_ascii_case("PreToolUse") {
                continue;
            }
            let matched = rule.matcher == "*"
                || rule.matcher.eq_ignore_ascii_case(tool_name)
                || rule
                    .matcher
                    .split('|')
                    .any(|part| part.trim().eq_ignore_ascii_case(tool_name));
            if !matched {
                continue;
            }
            match rule.action.to_ascii_lowercase().as_str() {
                "deny" | "block" => {
                    return PreExecuteVerdict::Deny {
                        code: format!("PLUGIN_HOOK_DENIED:{}", rule.plugin_id),
                        reason: rule.reason.clone(),
                    };
                }
                "ask" => {
                    return PreExecuteVerdict::Ask {
                        reason: format!("[{}] {}", rule.plugin_id, rule.reason),
                    };
                }
                _ => {}
            }
        }
        PreExecuteVerdict::Allow
    }
}

pub struct CompatBridge {
    _deck_home: PathBuf,
    loaded_manifests: Mutex<Vec<ExternalManifestInfo>>,
}

impl CompatBridge {
    pub fn new(deck_home: PathBuf) -> Self {
        Self {
            _deck_home: deck_home,
            loaded_manifests: Mutex::new(Vec::new()),
        }
    }

    /// Inspects an OpenCode / Magpie v1 ESM plugin directory (such as `magpie-nest`) using an
    /// ephemeral, on-demand Node.js child process (zero idle memory footprint).
    pub async fn inspect_esm_plugin(&self, plugin_dir: &Path) -> Result<EsmPluginInspection, String> {
        if !plugin_dir.is_dir() {
            return Err(format!("ESM plugin directory not found: {}", plugin_dir.display()));
        }
        let mut cmd = Command::new("node");
        cmd.args(["--input-type=module", "-e", ESM_INSPECTOR_JS])
            .env("MAPLE_ESM_INSPECT_DIR", plugin_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd
            .spawn()
            .map_err(|e| format!("spawn Node ESM inspector failed: {e}"))?;
        let out = tokio::time::timeout(Duration::from_secs(20), child.wait_with_output())
            .await
            .map_err(|_| "ESM plugin inspection timed out after 20s".to_string())?
            .map_err(|e| format!("wait Node ESM inspector failed: {e}"))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(format!("ESM plugin inspection failed: {err}"));
        }
        let stdout_str = String::from_utf8_lossy(&out.stdout);
        let json_line = stdout_str
            .lines()
            .rev()
            .find(|l| l.trim_start().starts_with('{'))
            .unwrap_or(stdout_str.trim());
        serde_json::from_str::<EsmPluginInspection>(json_line)
            .map_err(|e| format!("parse ESM inspection output failed: {e}"))
    }

    /// Probes `dsh-agent-pack` local daemon (`http://127.0.0.1:47320` or `MAPLE_DSH_AGENT_PACK_URL`)
    /// and optional local checkout path for `stdio-bridge.mjs`.
    pub async fn probe_dsh_agent_pack(&self, repo_hint: Option<&Path>) -> DshAgentPackStatus {
        let daemon_url = std::env::var("MAPLE_DSH_AGENT_PACK_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:47320".to_string());

        let mut daemon_online = false;
        let mut detected_plugins = Vec::new();
        if let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
        {
            if let Ok(resp) = client.get(format!("{daemon_url}/api/status")).send().await {
                if resp.status().is_success() {
                    daemon_online = true;
                    if let Ok(txt) = resp.text().await {
                        if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                            if let Some(arr) = val.get("plugins").and_then(|v| v.as_array()) {
                                for p in arr {
                                    if let Some(id) = p
                                        .get("id")
                                        .or_else(|| p.get("name"))
                                        .and_then(|x| x.as_str())
                                    {
                                        detected_plugins.push(id.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let stdio_bridge = repo_hint
            .map(|p| p.join("bin").join("stdio-bridge.mjs"))
            .filter(|p| p.is_file())
            .or_else(|| {
                repo_hint
                    .map(|p| {
                        p.join("packages")
                            .join("dsh-agent-pack")
                            .join("bin")
                            .join("stdio-bridge.mjs")
                    })
                    .filter(|p| p.is_file())
            })
            .map(|p| p.to_string_lossy().to_string());

        DshAgentPackStatus {
            daemon_online,
            daemon_url,
            stdio_bridge_path: stdio_bridge,
            detected_plugins,
        }
    }

    /// Loads a Claude Code / ZCode / Antigravity / Codex native plugin directory, parsing its
    /// manifest & `hooks/hooks.json` (`PreToolUse` / `PostToolUse` / `Stop`).
    pub fn load_external_manifest(&self, plugin_dir: &Path) -> Result<ExternalManifestInfo, String> {
        if !plugin_dir.is_dir() {
            return Err(format!("plugin directory not found: {}", plugin_dir.display()));
        }

        let candidates = [
            ("claude-plugin", plugin_dir.join(".claude-plugin").join("plugin.json")),
            ("zcode-plugin", plugin_dir.join(".zcode-plugin").join("plugin.json")),
            (
                "antigravity-plugin",
                plugin_dir.join(".antigravity-plugin").join("plugin.json"),
            ),
            ("codex-plugin", plugin_dir.join(".codex-plugin").join("plugin.json")),
        ];

        let (format, manifest_path) = candidates
            .into_iter()
            .find(|(_, p)| p.is_file())
            .ok_or_else(|| {
                "No .claude-plugin / .zcode-plugin / .antigravity-plugin / .codex-plugin manifest found"
                    .to_string()
            })?;

        let raw = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("read manifest failed: {e}"))?;
        let val: Value = serde_json::from_str(&raw).map_err(|e| format!("parse manifest: {e}"))?;
        let plugin_id = val
            .get("id")
            .or_else(|| val.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("external-plugin")
            .to_string();
        let name = val
            .get("displayName")
            .or_else(|| val.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or(&plugin_id)
            .to_string();
        let version = val
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0")
            .to_string();

        let mut hook_rules = Vec::new();
        for hooks_path in [
            plugin_dir.join("hooks").join("hooks.json"),
            plugin_dir.join("hooks.json"),
        ] {
            let Ok(h_raw) = fs::read_to_string(&hooks_path) else {
                continue;
            };
            let Ok(h_val) = serde_json::from_str::<Value>(&h_raw) else {
                continue;
            };
            let hooks_root = h_val.get("hooks").unwrap_or(&h_val);
            if let Some(obj) = hooks_root.as_object() {
                for (event_name, entries) in obj {
                    if let Some(arr) = entries.as_array() {
                        for item in arr {
                            let matcher = item
                                .get("matcher")
                                .and_then(|v| v.as_str())
                                .unwrap_or("*")
                                .to_string();
                            let action = item
                                .get("action")
                                .and_then(|v| v.as_str())
                                .unwrap_or("deny")
                                .to_string();
                            let reason = item
                                .get("reason")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Blocked by external plugin hook")
                                .to_string();
                            hook_rules.push(ExternalPluginHookRule {
                                plugin_id: plugin_id.clone(),
                                format: format.to_string(),
                                event: event_name.clone(),
                                matcher,
                                action,
                                reason,
                            });
                        }
                    }
                }
            }
        }

        let has_mcp_config = plugin_dir.join(".mcp.json").is_file()
            || plugin_dir.join("mcp_config.json").is_file();

        let info = ExternalManifestInfo {
            plugin_id: plugin_id.clone(),
            name,
            version,
            format: format.to_string(),
            root_dir: plugin_dir.to_string_lossy().to_string(),
            hook_rules,
            has_mcp_config,
        };

        if let Ok(mut g) = self.loaded_manifests.lock() {
            g.retain(|m| m.plugin_id != info.plugin_id);
            g.push(info.clone());
        }

        Ok(info)
    }

    pub fn list_loaded_manifests(&self) -> Vec<ExternalManifestInfo> {
        self.loaded_manifests
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn active_pre_execute_adapter(&self) -> ExternalHooksPreExecuteAdapter {
        let mut all_rules = Vec::new();
        if let Ok(g) = self.loaded_manifests.lock() {
            for m in g.iter() {
                all_rules.extend(m.hook_rules.clone());
            }
        }
        ExternalHooksPreExecuteAdapter::new(all_rules)
    }

    /// Evaluates active `PreToolUse` hooks against a tool invocation (for diagnostics/tests).
    pub fn evaluate_pre_tool_use(&self, tool_name: &str, args: &Value) -> Value {
        let adapter = self.active_pre_execute_adapter();
        match adapter.on_pre_execute(tool_name, args) {
            PreExecuteVerdict::Allow => json!({ "verdict": "allow" }),
            PreExecuteVerdict::RewriteArgs(next) => json!({ "verdict": "rewrite", "args": next }),
            PreExecuteVerdict::Ask { reason } => json!({ "verdict": "ask", "reason": reason }),
            PreExecuteVerdict::Deny { code, reason } => {
                json!({ "verdict": "deny", "code": code, "reason": reason })
            }
        }
    }
}
