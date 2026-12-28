//! MCP Federation Manager: Auto-discovers local stdio MCP servers (strictly redacting secrets),
//! dynamically mounts them via live stdio JSON-RPC 2.0 as `fed_<id>_<tool>`, and discovers
//! SEP-1865 MCP Apps (`ui://`) resources for sandboxed rendering inside MapleOS.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex as AsyncMutex;

use crate::mcp_gateway::MCP_PROTOCOL_VERSION;

#[derive(Debug, Clone)]
struct DiscoveredInternalServer {
    id: String,
    name: String,
    source: String,
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    env: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SanitizedFederatedServer {
    pub id: String,
    pub name: String,
    pub source: String,
    pub transport: String,
    pub command: String,
    pub args_preview: Vec<String>,
    pub cwd: String,
    pub env_key_count: usize,
    pub mounted: bool,
    pub prefix: String,
    pub tool_count: usize,
    pub ui_resource_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FederatedToolDescriptor {
    pub server_id: String,
    pub prefix: String,
    pub raw_name: String,
    pub full_name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FederatedUiResource {
    pub server_id: String,
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountedServerSummary {
    pub server_id: String,
    pub name: String,
    pub prefix: String,
    pub tool_count: usize,
    pub ui_resources: Vec<FederatedUiResource>,
    pub tools: Vec<FederatedToolDescriptor>,
}

struct LiveStdioConnection {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl LiveStdioConnection {
    async fn rpc_request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let req_id = self.next_id;
        let req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("write stdio MCP `{method}` failed: {e}"))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| format!("flush stdio MCP `{method}` failed: {e}"))?;

        let fut = async {
            let mut buf = String::new();
            loop {
                buf.clear();
                let n = self
                    .stdout
                    .read_line(&mut buf)
                    .await
                    .map_err(|e| format!("read stdio MCP failed: {e}"))?;
                if n == 0 {
                    return Err("Federated stdio MCP server closed stdout unexpectedly".to_string());
                }
                let trimmed = buf.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    // Ignore non-JSON log lines written to stdout by noisy servers
                    continue;
                };
                // Skip notifications without matching id
                let Some(resp_id) = val.get("id") else {
                    continue;
                };
                if resp_id.as_u64() != Some(req_id) && resp_id.as_str() != Some(&req_id.to_string())
                {
                    continue;
                }
                if let Some(err) = val.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Federated MCP RPC error");
                    return Err(msg.to_string());
                }
                return Ok(val.get("result").cloned().unwrap_or(Value::Null));
            }
        };

        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| format!("Federated MCP `{method}` timed out after {}ms", timeout.as_millis()))?
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let req = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        self.stdin.flush().await.map_err(|e| e.to_string())
    }
}

struct MountedServerHandle {
    server_id: String,
    name: String,
    prefix: String,
    tools: Vec<FederatedToolDescriptor>,
    ui_resources: Vec<FederatedUiResource>,
    conn: Arc<AsyncMutex<LiveStdioConnection>>,
}

pub fn sanitize_federated_id(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let clean = out.trim_matches('_').chars().take(40).collect::<String>();
    if clean.is_empty() {
        "server".to_string()
    } else {
        clean
    }
}

/// Strictly redacts secret values in CLI argument previews (absorbed from `local-mcp-hub`).
pub fn redact_secret_text(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    for prefix in [
        "sk-",
        "ghp_",
        "gho_",
        "maple_gw_",
        "xoxb-",
        "xoxp-",
        "aiza",
        "bearer ",
    ] {
        if lower.starts_with(prefix) && raw.len() > 8 {
            return format!("{}***", &raw[..prefix.len().min(6)]);
        }
    }
    raw.to_string()
}

pub fn redact_args_preview(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut redact_next = false;
    let secret_words = [
        "token",
        "key",
        "secret",
        "password",
        "passwd",
        "auth",
        "credential",
        "bearer",
    ];

    for arg in args {
        if redact_next {
            out.push("***".to_string());
            redact_next = false;
            continue;
        }
        let lower = arg.to_ascii_lowercase();
        if let Some(eq_idx) = arg.find('=') {
            let lhs = &lower[..eq_idx];
            if secret_words.iter().any(|w| lhs.contains(w)) {
                out.push(format!("{}=***", &arg[..eq_idx]));
                continue;
            }
        }
        if lower.starts_with('-') && secret_words.iter().any(|w| lower.contains(w)) {
            out.push(arg.clone());
            redact_next = true;
            continue;
        }
        out.push(redact_secret_text(arg));
    }
    out
}

pub struct McpFederationManager {
    deck_home: PathBuf,
    discovered: Mutex<HashMap<String, DiscoveredInternalServer>>,
    mounted: Mutex<HashMap<String, MountedServerHandle>>,
}

impl McpFederationManager {
    pub fn new(deck_home: PathBuf) -> Self {
        Self {
            deck_home,
            discovered: Mutex::new(HashMap::new()),
            mounted: Mutex::new(HashMap::new()),
        }
    }

    fn resolve_config_sources(&self) -> Vec<(String, PathBuf)> {
        if let Ok(env_val) = std::env::var("MAPLE_MCP_FEDERATION_SOURCES") {
            let trimmed = env_val.trim();
            if !trimmed.is_empty() {
                if let Ok(arr) = serde_json::from_str::<Vec<String>>(trimmed) {
                    return arr
                        .into_iter()
                        .enumerate()
                        .filter(|(_, p)| !p.trim().is_empty())
                        .map(|(idx, p)| (format!("env-{idx}"), PathBuf::from(p.trim())))
                        .collect();
                }
                return vec![("env-0".to_string(), PathBuf::from(trimmed))];
            }
        }

        let mut sources = vec![(
            "maple-federation".to_string(),
            self.deck_home.join("federation.json"),
        )];
        if let Some(home) = dirs::home_dir() {
            sources.push(("claude".to_string(), home.join(".claude.json")));
            sources.push((
                "gemini-settings".to_string(),
                home.join(".gemini").join("settings.json"),
            ));
            sources.push((
                "antigravity".to_string(),
                home.join(".gemini")
                    .join("antigravity")
                    .join("mcp_config.json"),
            ));
            sources.push((
                "workbuddy".to_string(),
                home.join(".workbuddy").join("mcp.json"),
            ));
        }
        sources
    }

    /// Scans all configured local MCP JSON files + auto-detected Memloom stdio MCP,
    /// returning strictly sanitized descriptors with zero secret values exposed.
    pub fn discover(&self) -> Vec<SanitizedFederatedServer> {
        let mut found: HashMap<String, DiscoveredInternalServer> = HashMap::new();

        for (label, file_path) in self.resolve_config_sources() {
            let Ok(raw) = fs::read_to_string(&file_path) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(servers_obj) = val
                .get("mcpServers")
                .or_else(|| val.get("mcp_servers"))
                .and_then(|v| v.as_object())
            else {
                continue;
            };

            for (raw_name, cfg) in servers_obj {
                let Some(cmd) = cfg
                    .get("command")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let args: Vec<String> = cfg
                    .get("args")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let cwd = cfg
                    .get("cwd")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut env_map = HashMap::new();
                if let Some(env_obj) = cfg.get("env").and_then(|v| v.as_object()) {
                    for (k, v) in env_obj {
                        if let Some(s) = v.as_str() {
                            env_map.insert(k.clone(), s.to_string());
                        }
                    }
                }
                let id = sanitize_federated_id(raw_name);
                found.entry(id.clone()).or_insert(DiscoveredInternalServer {
                    id,
                    name: raw_name.clone(),
                    source: label.clone(),
                    command: cmd.to_string(),
                    args,
                    cwd,
                    env: env_map,
                });
            }
        }

        // Auto-detect local Memloom MCP binary (`~/.mnemon/bin/memloom-mcp.mjs` or `~/.memloom/bin/memloom-mcp.mjs`)
        if std::env::var("MAPLE_MCP_FEDERATION_SOURCES").is_err() {
            if let Some(home) = dirs::home_dir() {
                for cand_root in [home.join(".mnemon"), home.join(".memloom")] {
                    let mcp_script = cand_root.join("bin").join("memloom-mcp.mjs");
                    if mcp_script.is_file() {
                        found
                            .entry("memloom".to_string())
                            .or_insert(DiscoveredInternalServer {
                                id: "memloom".to_string(),
                                name: "memloom".to_string(),
                                source: "auto:memloom".to_string(),
                                command: "node".to_string(),
                                args: vec![mcp_script.to_string_lossy().to_string()],
                                cwd: Some(cand_root.to_string_lossy().to_string()),
                                env: HashMap::new(),
                            });
                        break;
                    }
                }
            }
        }

        if let Ok(mut guard) = self.discovered.lock() {
            *guard = found.clone();
        }

        let mounted_guard = self.mounted.lock().ok();
        let mut list: Vec<SanitizedFederatedServer> = found
            .values()
            .map(|srv| {
                let m = mounted_guard.as_ref().and_then(|g| g.get(&srv.id));
                SanitizedFederatedServer {
                    id: srv.id.clone(),
                    name: srv.name.clone(),
                    source: srv.source.clone(),
                    transport: "stdio".to_string(),
                    command: srv.command.clone(),
                    args_preview: redact_args_preview(&srv.args),
                    cwd: srv.cwd.clone().unwrap_or_default(),
                    env_key_count: srv.env.len(),
                    mounted: m.is_some(),
                    prefix: m
                        .map(|h| h.prefix.clone())
                        .unwrap_or_else(|| format!("fed_{}_", srv.id)),
                    tool_count: m.map(|h| h.tools.len()).unwrap_or(0),
                    ui_resource_count: m.map(|h| h.ui_resources.len()).unwrap_or(0),
                }
            })
            .collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }

    /// Registers an ad-hoc stdio server spec directly (used by `dsh-agent-pack` bridge or tests).
    #[allow(clippy::too_many_arguments)]
    pub fn register_server(
        &self,
        id: &str,
        name: &str,
        source: &str,
        command: &str,
        args: Vec<String>,
        cwd: Option<String>,
        env: HashMap<String, String>,
    ) -> String {
        let clean_id = sanitize_federated_id(id);
        if let Ok(mut g) = self.discovered.lock() {
            g.insert(
                clean_id.clone(),
                DiscoveredInternalServer {
                    id: clean_id.clone(),
                    name: name.to_string(),
                    source: source.to_string(),
                    command: command.to_string(),
                    args,
                    cwd,
                    env,
                },
            );
        }
        clean_id
    }

    /// Spawns and initializes a discovered stdio MCP server, mounting its tools under `prefix`
    /// (default `fed_<id>_`) and discovering any SEP-1865 `ui://` MCP App resources.
    pub async fn mount(
        &self,
        server_id: &str,
        custom_prefix: Option<&str>,
    ) -> Result<MountedServerSummary, String> {
        let clean_id = sanitize_federated_id(server_id);
        let spec = {
            let existing = self
                .discovered
                .lock()
                .ok()
                .and_then(|g| g.get(&clean_id).cloned());
            match existing {
                Some(s) => s,
                None => {
                    let _ = self.discover();
                    self.discovered
                        .lock()
                        .ok()
                        .and_then(|g| g.get(&clean_id).cloned())
                        .ok_or_else(|| format!("Federated MCP server `{clean_id}` not found"))?
                }
            }
        };

        let mut prefix = custom_prefix
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("fed_{}_", spec.id));
        if !prefix.ends_with('_') {
            prefix.push('_');
        }

        // Unmount previous instance if already mounted
        let _ = self.unmount(&clean_id);

        let is_js = Path::new(&spec.command)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "js" | "mjs" | "cjs"));

        let mut cmd = if is_js {
            let mut c = Command::new("node");
            c.arg(&spec.command);
            c
        } else {
            Command::new(&spec.command)
        };
        cmd.args(&spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(ref cwd) = spec.cwd {
            if Path::new(cwd).is_dir() {
                cmd.current_dir(cwd);
            }
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("spawn federated MCP `{}` failed: {e}", spec.name))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "failed to open child stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "failed to open child stdout".to_string())?;

        let mut conn = LiveStdioConnection {
            _child: child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 0,
        };

        let _init = conn
            .rpc_request(
                "initialize",
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": { "experimental": { "mcpApps": true } },
                    "clientInfo": { "name": "maple-os-federation", "version": env!("CARGO_PKG_VERSION") }
                }),
                Duration::from_secs(12),
            )
            .await?;
        let _ = conn.notify("notifications/initialized", json!({})).await;

        // Fetch tools/list
        let tools_res = conn
            .rpc_request("tools/list", json!({}), Duration::from_secs(10))
            .await?;
        let mut tools = Vec::new();
        if let Some(arr) = tools_res.get("tools").and_then(|v| v.as_array()) {
            for t in arr {
                let Some(raw_name) = t.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                let desc = t
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let schema = t
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                tools.push(FederatedToolDescriptor {
                    server_id: spec.id.clone(),
                    prefix: prefix.clone(),
                    raw_name: raw_name.to_string(),
                    full_name: format!("{prefix}{raw_name}"),
                    description: format!("[Federated: {}] {desc}", spec.name),
                    input_schema: schema,
                });
            }
        }

        // Probe resources/list (optional — servers without resources simply return an error)
        let mut ui_resources = Vec::new();
        if let Ok(res_list) = conn
            .rpc_request("resources/list", json!({}), Duration::from_secs(5))
            .await
        {
            if let Some(arr) = res_list.get("resources").and_then(|v| v.as_array()) {
                for r in arr {
                    let Some(uri) = r.get("uri").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if uri.starts_with("ui://") {
                        ui_resources.push(FederatedUiResource {
                            server_id: spec.id.clone(),
                            uri: uri.to_string(),
                            name: r
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or(uri)
                                .to_string(),
                            description: r
                                .get("description")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            mime_type: r
                                .get("mimeType")
                                .and_then(|v| v.as_str())
                                .unwrap_or("text/html")
                                .to_string(),
                        });
                    }
                }
            }
        }

        let summary = MountedServerSummary {
            server_id: spec.id.clone(),
            name: spec.name.clone(),
            prefix: prefix.clone(),
            tool_count: tools.len(),
            ui_resources: ui_resources.clone(),
            tools: tools.clone(),
        };

        let handle = MountedServerHandle {
            server_id: spec.id.clone(),
            name: spec.name,
            prefix,
            tools,
            ui_resources,
            conn: Arc::new(AsyncMutex::new(conn)),
        };

        if let Ok(mut g) = self.mounted.lock() {
            g.insert(spec.id, handle);
        }

        Ok(summary)
    }

    pub fn unmount(&self, server_id: &str) -> bool {
        let clean_id = sanitize_federated_id(server_id);
        self.mounted
            .lock()
            .ok()
            .and_then(|mut g| g.remove(&clean_id))
            .is_some()
    }

    pub fn list_mounted(&self) -> Vec<MountedServerSummary> {
        let Ok(g) = self.mounted.lock() else {
            return Vec::new();
        };
        let mut out: Vec<MountedServerSummary> = g
            .values()
            .map(|h| MountedServerSummary {
                server_id: h.server_id.clone(),
                name: h.name.clone(),
                prefix: h.prefix.clone(),
                tool_count: h.tools.len(),
                ui_resources: h.ui_resources.clone(),
                tools: h.tools.clone(),
            })
            .collect();
        out.sort_by(|a, b| a.server_id.cmp(&b.server_id));
        out
    }

    pub fn list_federated_tools(&self) -> Vec<FederatedToolDescriptor> {
        let Ok(g) = self.mounted.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for h in g.values() {
            out.extend(h.tools.clone());
        }
        out.sort_by(|a, b| a.full_name.cmp(&b.full_name));
        out
    }

    pub fn list_ui_resources(&self) -> Vec<FederatedUiResource> {
        let Ok(g) = self.mounted.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for h in g.values() {
            out.extend(h.ui_resources.clone());
        }
        out.sort_by(|a, b| a.uri.cmp(&b.uri));
        out
    }

    pub fn has_tool(&self, full_name: &str) -> bool {
        self.mounted
            .lock()
            .ok()
            .is_some_and(|g| g.values().any(|h| h.tools.iter().any(|t| t.full_name == full_name)))
    }

    pub async fn call_tool(&self, full_name: &str, arguments: Value) -> Result<Value, String> {
        let target = {
            let g = self
                .mounted
                .lock()
                .map_err(|_| "federation lock poisoned".to_string())?;
            g.values().find_map(|h| {
                h.tools
                    .iter()
                    .find(|t| t.full_name == full_name)
                    .map(|t| (t.raw_name.clone(), Arc::clone(&h.conn)))
            })
        };
        let Some((raw_name, conn)) = target else {
            return Err(format!("Federated tool `{full_name}` is not mounted"));
        };
        let mut locked = conn.lock().await;
        locked
            .rpc_request(
                "tools/call",
                json!({ "name": raw_name, "arguments": arguments }),
                Duration::from_secs(30),
            )
            .await
    }

    pub async fn read_ui_resource(&self, uri: &str) -> Result<(String, String), String> {
        if !uri.starts_with("ui://") {
            return Err("Only `ui://` MCP App resources are permitted".to_string());
        }
        let target = {
            let g = self
                .mounted
                .lock()
                .map_err(|_| "federation lock poisoned".to_string())?;
            g.values().find_map(|h| {
                h.ui_resources
                    .iter()
                    .find(|r| r.uri == uri)
                    .map(|_| Arc::clone(&h.conn))
            })
        };
        let Some(conn) = target else {
            return Err(format!("MCP App resource `{uri}` is not mounted"));
        };
        let mut locked = conn.lock().await;
        let res = locked
            .rpc_request(
                "resources/read",
                json!({ "uri": uri }),
                Duration::from_secs(10),
            )
            .await?;

        let contents = res
            .get("contents")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .ok_or_else(|| format!("MCP App `{uri}` returned empty contents"))?;
        let mime = contents
            .get("mimeType")
            .and_then(|v| v.as_str())
            .unwrap_or("text/html; charset=utf-8")
            .to_string();
        let text = contents
            .get("text")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("MCP App `{uri}` did not include text HTML"))?
            .to_string();
        Ok((mime, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_cli_secrets_and_normalizes_server_ids() {
        assert_eq!(sanitize_federated_id("My Memloom! Server"), "my_memloom_server");
        let args = vec![
            "--api-key".to_string(),
            "sk-live-secret-9999".to_string(),
            "--token=ghp_abc123456789".to_string(),
            "--mode".to_string(),
            "stdio".to_string(),
            "maple_gw_deadbeef1234".to_string(),
        ];
        let clean = redact_args_preview(&args);
        assert_eq!(clean[0], "--api-key");
        assert_eq!(clean[1], "***");
        assert_eq!(clean[2], "--token=***");
        assert_eq!(clean[3], "--mode");
        assert_eq!(clean[4], "stdio");
        assert!(clean[5].ends_with("***"));
        assert!(!clean.join(" ").contains("secret-9999"));
        assert!(!clean.join(" ").contains("ghp_abc123456789"));
        assert!(!clean.join(" ").contains("deadbeef1234"));
    }
}
