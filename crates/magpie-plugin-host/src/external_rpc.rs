use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::Duration;

use magpie_contracts::plugin::{validate_plugin_manifest, PluginManifest, PluginTier};
use serde_json::{json, Value};

use crate::DeckPlugin;

const MAX_RPC_LINE_BYTES: usize = 64 * 1024;
const MAX_PLUGIN_BYTES: u64 = 16 * 1024 * 1024;
const RPC_TIMEOUT: Duration = Duration::from_secs(3);

pub fn is_safe_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !id.contains("..")
}

pub fn load_manifest_from_dir(plugin_dir: &Path) -> Result<PluginManifest, String> {
    let raw = fs::read_to_string(plugin_dir.join("magpie-plugin.json"))
        .map_err(|e| format!("Missing or unreadable magpie-plugin.json: {e}"))?;
    let manifest: PluginManifest =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid magpie-plugin.json: {e}"))?;
    validate_plugin_manifest(&manifest).map_err(|e| e.to_string())?;
    if manifest.tier != PluginTier::ExternalRpc {
        return Err("Only external-rpc plugins can be loaded via stdio-jsonrpc host".to_string());
    }
    if !is_safe_plugin_id(&manifest.id) {
        return Err(format!("Unsafe plugin id `{}`", manifest.id));
    }
    Ok(manifest)
}

fn copy_plugin_dir_bounded(src: &Path, dst: &Path, total: &mut u64) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir plugin dir failed: {e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("read plugin dir failed: {e}"))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), ".git" | "node_modules") {
            continue;
        }
        let p = entry.path();
        let target = dst.join(&name);
        if p.is_dir() {
            copy_plugin_dir_bounded(&p, &target, total)?;
        } else if p.is_file() {
            let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            *total = total.saturating_add(sz);
            if *total > MAX_PLUGIN_BYTES {
                return Err("External plugin directory exceeds 16 MiB limit".to_string());
            }
            fs::copy(&p, &target).map_err(|e| format!("copy plugin file failed: {e}"))?;
        }
    }
    Ok(())
}

pub fn install_plugin_dir(deck_home: &Path, source_dir: &Path) -> Result<PathBuf, String> {
    if !source_dir.is_dir() {
        return Err(format!("Plugin directory not found: {}", source_dir.display()));
    }
    let manifest = load_manifest_from_dir(source_dir)?;
    let dest = deck_home.join("plugins").join(&manifest.id);
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    let mut total = 0_u64;
    if let Err(err) = copy_plugin_dir_bounded(source_dir, &dest, &mut total) {
        let _ = fs::remove_dir_all(&dest);
        return Err(err);
    }
    Ok(dest)
}

pub fn resolve_ui_slot_path(
    plugin_dir: &Path,
    entry_rel: &str,
) -> Result<PathBuf, String> {
    let rel = Path::new(entry_rel);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err("Unsafe uiSlot entry path traversal rejected".to_string());
    }
    let root = plugin_dir
        .canonicalize()
        .map_err(|e| format!("Plugin root not found: {e}"))?;
    let target = root
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("UI slot entry not found: {e}"))?;
    if !target.starts_with(&root) {
        return Err("UI slot entry escapes plugin directory".to_string());
    }
    Ok(target)
}

struct RunningChild {
    child: Child,
    stdin: ChildStdin,
    stdout_rx: Mutex<mpsc::Receiver<Result<String, String>>>,
    seq: u64,
}

fn spawn_stdout_reader(stdout: ChildStdout) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(Err("plugin stdout closed (process exited)".to_string()));
                    break;
                }
                Ok(_) => {
                    if line.len() > MAX_RPC_LINE_BYTES {
                        let _ = tx.send(Err("JSON-RPC response exceeded 64 KB cap".to_string()));
                        break;
                    }
                    if tx.send(Ok(line)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(format!("plugin stdout read error: {e}")));
                    break;
                }
            }
        }
    });
    rx
}

/// Out-of-process isolated `stdio JSON-RPC` plugin runtime with sanitized environment.
pub struct ExternalRpcPlugin {
    manifest: PluginManifest,
    plugin_dir: PathBuf,
    running: Option<RunningChild>,
}

impl ExternalRpcPlugin {
    pub fn from_dir(plugin_dir: PathBuf) -> Result<Self, String> {
        let manifest = load_manifest_from_dir(&plugin_dir)?;
        Ok(Self {
            manifest,
            plugin_dir,
            running: None,
        })
    }

    fn send_rpc_internal(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let Some(rc) = self.running.as_mut() else {
            return Err("External plugin process is not running".to_string());
        };
        if let Ok(Some(status)) = rc.child.try_wait() {
            self.running = None;
            return Err(format!("External plugin process exited unexpectedly ({status})"));
        }

        rc.seq += 1;
        let id = rc.seq;
        let req_line = format!(
            "{}\n",
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params
            })
        );
        if req_line.len() > MAX_RPC_LINE_BYTES {
            return Err("JSON-RPC request payload exceeded 64 KB cap".to_string());
        }
        if let Err(e) = rc.stdin.write_all(req_line.as_bytes()).and_then(|_| rc.stdin.flush()) {
            let _ = rc.child.kill();
            let _ = rc.child.wait();
            self.running = None;
            return Err(format!("Failed writing to plugin stdin: {e}"));
        }

        let recv_res = rc
            .stdout_rx
            .lock()
            .map_err(|_| "stdout receiver lock poisoned".to_string())
            .and_then(|rx| {
                rx.recv_timeout(RPC_TIMEOUT)
                    .map_err(|_| "timeout".to_string())
            });
        match recv_res {
            Ok(Ok(line)) => {
                let val: Value = serde_json::from_str(line.trim())
                    .map_err(|e| format!("Malformed JSON-RPC response: {e}"))?;
                if let Some(err) = val.get("error") {
                    return Err(format!("Plugin RPC error: {err}"));
                }
                Ok(val.get("result").cloned().unwrap_or(Value::Null))
            }
            Ok(Err(err)) => {
                let _ = rc.child.kill();
                let _ = rc.child.wait();
                self.running = None;
                Err(err)
            }
            Err(_) => {
                if let Ok(Some(status)) = rc.child.try_wait() {
                    self.running = None;
                    Err(format!("External plugin crashed during `{method}` ({status})"))
                } else {
                    Err(format!("External plugin `{method}` timed out after 3s"))
                }
            }
        }
    }
}

impl DeckPlugin for ExternalRpcPlugin {
    fn manifest(&self) -> PluginManifest {
        self.manifest.clone()
    }

    fn start(&mut self) -> Result<(), String> {
        if let Some(rc) = self.running.as_mut() {
            if let Ok(None) = rc.child.try_wait() {
                return Ok(());
            }
            self.running = None;
        }

        let rt = self
            .manifest
            .runtime
            .as_ref()
            .ok_or_else(|| "Missing runtime for external plugin".to_string())?;
        let mut cmd = Command::new(&rt.command);
        cmd.args(&rt.args)
            .current_dir(&self.plugin_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        // Strict least-privilege environment: strip host secrets & daemon tokens
        cmd.env_clear();
        for key in ["PATH", "SYSTEMROOT", "TEMP", "TMP", "PATHEXT"] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.env("MAGPIE_PLUGIN_ID", &self.manifest.id);
        cmd.env("MAGPIE_PLUGIN_DIR", &self.plugin_dir);

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed spawning `{}`: {e}", rt.command))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Missing stdin pipe".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Missing stdout pipe".to_string())?;

        self.running = Some(RunningChild {
            child,
            stdin,
            stdout_rx: Mutex::new(spawn_stdout_reader(stdout)),
            seq: 0,
        });

        let init = self.send_rpc_internal("initialize", json!({ "protocolVersion": 2 }));
        if let Err(err) = init {
            let _ = self.stop();
            return Err(err);
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        if let Some(mut rc) = self.running.take() {
            let _ = rc.child.kill();
            let _ = rc.child.wait();
        }
        Ok(())
    }

    fn memory_bytes_estimate(&self) -> u64 {
        if self.running.is_some() {
            18_000_000
        } else {
            0
        }
    }

    fn call_jsonrpc(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.send_rpc_internal(method, params)
    }

    fn plugin_dir(&self) -> Option<&Path> {
        Some(&self.plugin_dir)
    }
}

impl Drop for ExternalRpcPlugin {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn external_rpc_sanitizes_env_and_injects_plugin_vars() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("magpie-ext-env-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("magpie-plugin.json"),
            r#"{
  "schema": "magpie-deck.plugin.v2",
  "id": "test.env-check",
  "name": { "en": "Env Check", "zh": "环境检查" },
  "version": "1.0.0",
  "tier": "external-rpc",
  "runtime": {
    "command": "node",
    "args": ["index.mjs"],
    "transport": "stdio-jsonrpc"
  },
  "activationEvents": ["onStartup"],
  "permissions": ["sessions:read"]
}"#,
        )
        .unwrap();

        fs::write(
            dir.join("index.mjs"),
            r#"import { createInterface } from "node:readline";
const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  const req = JSON.parse(line);
  if (req.method === "initialize") {
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: req.id, result: { ok: true } }) + "\n");
  } else if (req.method === "env") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: req.id,
      result: {
        home: process.env.HOME ?? null,
        userprofile: process.env.USERPROFILE ?? null,
        magpieDeckHome: process.env.MAGPIE_DECK_HOME ?? null,
        pluginId: process.env.MAGPIE_PLUGIN_ID ?? null,
        pluginDir: process.env.MAGPIE_PLUGIN_DIR ?? null
      }
    }) + "\n");
  }
});
"#,
        )
        .unwrap();

        let prev_home = std::env::var_os("HOME");
        let prev_userprofile = std::env::var_os("USERPROFILE");
        let prev_deck_home = std::env::var_os("MAGPIE_DECK_HOME");
        std::env::set_var("HOME", "/secret/home");
        std::env::set_var("USERPROFILE", "C:\\secret\\profile");
        std::env::set_var("MAGPIE_DECK_HOME", "C:\\secret\\deck");

        let mut plugin = ExternalRpcPlugin::from_dir(dir.clone()).unwrap();
        plugin.start().unwrap();
        let env_res = plugin.call_jsonrpc("env", json!({})).unwrap();
        assert_eq!(env_res["home"], Value::Null, "HOME must be stripped");
        assert_eq!(env_res["userprofile"], Value::Null, "USERPROFILE must be stripped");
        assert_eq!(env_res["magpieDeckHome"], Value::Null, "MAGPIE_DECK_HOME must be stripped");
        assert_eq!(env_res["pluginId"], "test.env-check");
        assert_eq!(env_res["pluginDir"], dir.to_string_lossy().as_ref());

        let _ = plugin.stop();
        match prev_home {
            Some(v) => std::env::set_var("HOME", v),
            None => std::env::remove_var("HOME"),
        }
        match prev_userprofile {
            Some(v) => std::env::set_var("USERPROFILE", v),
            None => std::env::remove_var("USERPROFILE"),
        }
        match prev_deck_home {
            Some(v) => std::env::set_var("MAGPIE_DECK_HOME", v),
            None => std::env::remove_var("MAGPIE_DECK_HOME"),
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
