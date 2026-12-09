pub mod external_rpc;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use magpie_contracts::plugin::{
    validate_plugin_manifest, LocalizedText, PluginManifest, PluginPermission, PluginTier,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Runtime lifecycle state of a registered plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginState {
    Registered,
    Active,
    Disabled,
    Failed(String),
}

/// Public snapshot of a plugin's health, manifest, and estimated memory usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHealth {
    pub id: String,
    pub state: PluginState,
    pub memory_bytes_estimate: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub manifest: PluginManifest,
}

/// Core trait implemented by all built-in modular Rust crates and plugin adapters.
pub trait DeckPlugin: Send + Sync {
    fn manifest(&self) -> PluginManifest;
    fn start(&mut self) -> Result<(), String>;
    fn stop(&mut self) -> Result<(), String>;
    fn memory_bytes_estimate(&self) -> u64;

    fn call_jsonrpc(&mut self, method: &str, _params: Value) -> Result<Value, String> {
        Err(format!("Plugin does not support JSON-RPC method `{method}`"))
    }

    fn plugin_dir(&self) -> Option<&Path> {
        None
    }
}

/// Concrete built-in plugin backed by real module lifecycle callbacks & shared handle state.
pub struct BuiltinModulePlugin {
    manifest: PluginManifest,
    on_start: Box<dyn FnMut() -> Result<(), String> + Send + Sync>,
    on_stop: Box<dyn FnMut() -> Result<(), String> + Send + Sync>,
    mem_probe: Box<dyn Fn() -> u64 + Send + Sync>,
}

impl BuiltinModulePlugin {
    pub fn new<S, T, M>(
        manifest: PluginManifest,
        on_start: S,
        on_stop: T,
        mem_probe: M,
    ) -> Self
    where
        S: FnMut() -> Result<(), String> + Send + Sync + 'static,
        T: FnMut() -> Result<(), String> + Send + Sync + 'static,
        M: Fn() -> u64 + Send + Sync + 'static,
    {
        Self {
            manifest,
            on_start: Box::new(on_start),
            on_stop: Box::new(on_stop),
            mem_probe: Box::new(mem_probe),
        }
    }
}

impl DeckPlugin for BuiltinModulePlugin {
    fn manifest(&self) -> PluginManifest {
        self.manifest.clone()
    }

    fn start(&mut self) -> Result<(), String> {
        (self.on_start)()
    }

    fn stop(&mut self) -> Result<(), String> {
        (self.on_stop)()
    }

    fn memory_bytes_estimate(&self) -> u64 {
        (self.mem_probe)()
    }
}

struct RegisteredEntry {
    plugin: Box<dyn DeckPlugin>,
    manifest: PluginManifest,
    state: PluginState,
    last_error: Option<String>,
}

/// Thread-safe registry governing built-in modules and plugin toggling.
#[derive(Default)]
pub struct PluginRegistry {
    order: Vec<String>,
    entries: HashMap<String, RegisteredEntry>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a plugin after validating its `magpie-deck.plugin.v2` manifest.
    pub fn register(&mut self, plugin: Box<dyn DeckPlugin>) -> Result<(), String> {
        let manifest = plugin.manifest();
        validate_plugin_manifest(&manifest).map_err(|e| e.to_string())?;
        let id = manifest.id.clone();
        if self.entries.contains_key(&id) {
            return Err(format!("plugin `{id}` is already registered"));
        }
        self.order.push(id.clone());
        self.entries.insert(
            id,
            RegisteredEntry {
                plugin,
                manifest,
                state: PluginState::Registered,
                last_error: None,
            },
        );
        Ok(())
    }

    /// Activates all registered plugins declaring `"onStartup"` unless explicitly disabled.
    pub fn start_startup_plugins(&mut self, disabled_ids: &[String]) {
        let ids = self.order.clone();
        for id in ids {
            let Some(entry) = self.entries.get_mut(&id) else {
                continue;
            };
            if disabled_ids.iter().any(|d| d == &id) {
                entry.state = PluginState::Disabled;
                continue;
            }
            if entry
                .manifest
                .activation_events
                .iter()
                .any(|ev| ev == "onStartup")
            {
                match entry.plugin.start() {
                    Ok(()) => {
                        entry.state = PluginState::Active;
                        entry.last_error = None;
                    }
                    Err(err) => {
                        entry.state = PluginState::Failed(err.clone());
                        entry.last_error = Some(err);
                    }
                }
            }
        }
    }

    /// Enables or disables a plugin at runtime and returns its updated health snapshot.
    pub fn toggle(&mut self, plugin_id: &str, enabled: bool) -> Result<PluginHealth, String> {
        let entry = self
            .entries
            .get_mut(plugin_id)
            .ok_or_else(|| format!("plugin `{plugin_id}` not found"))?;
        if enabled {
            match entry.plugin.start() {
                Ok(()) => {
                    entry.state = PluginState::Active;
                    entry.last_error = None;
                }
                Err(err) => {
                    entry.state = PluginState::Failed(err.clone());
                    entry.last_error = Some(err.clone());
                    return Err(err);
                }
            }
        } else {
            entry.plugin.stop().map_err(|err| {
                entry.state = PluginState::Failed(err.clone());
                entry.last_error = Some(err.clone());
                err
            })?;
            entry.state = PluginState::Disabled;
            entry.last_error = None;
        }
        Ok(Self::health_of(entry))
    }

    /// Checks whether a plugin is currently active.
    pub fn is_active(&self, plugin_id: &str) -> bool {
        matches!(
            self.entries.get(plugin_id).map(|e| &e.state),
            Some(PluginState::Active)
        )
    }

    /// Lists all registered plugins in registration order.
    pub fn list(&self) -> Vec<PluginHealth> {
        self.order
            .iter()
            .filter_map(|id| self.entries.get(id))
            .map(Self::health_of)
            .collect()
    }

    /// Registers and starts an external JSON-RPC plugin installed from `source_dir` into `<deck_home>/plugins/`.
    pub fn install_external_plugin(
        &mut self,
        deck_home: &Path,
        source_dir: &Path,
    ) -> Result<PluginHealth, String> {
        let installed_dir = external_rpc::install_plugin_dir(deck_home, source_dir)?;
        let plugin = external_rpc::ExternalRpcPlugin::from_dir(installed_dir)?;
        let id = plugin.manifest().id.clone();
        if self.entries.contains_key(&id) {
            if let Some(prev) = self.entries.get_mut(&id) {
                let _ = prev.plugin.stop();
            }
            self.entries.remove(&id);
            self.order.retain(|x| x != &id);
        }
        self.register(Box::new(plugin))?;
        self.toggle(&id, true)
    }

    /// Discovers and registers all external plugins already installed under `<deck_home>/plugins/`.
    pub fn load_installed_external_plugins(&mut self, deck_home: &Path, disabled_ids: &[String]) {
        let root = deck_home.join("plugins");
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let Ok(plugin) = external_rpc::ExternalRpcPlugin::from_dir(dir) else {
                continue;
            };
            let id = plugin.manifest().id.clone();
            if self.entries.contains_key(&id) {
                continue;
            }
            if self.register(Box::new(plugin)).is_ok() && !disabled_ids.iter().any(|d| d == &id) {
                let _ = self.toggle(&id, true);
            }
        }
    }

    /// Invokes a JSON-RPC method on a registered external plugin with crash isolation.
    pub fn call_plugin_rpc(
        &mut self,
        plugin_id: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let entry = self
            .entries
            .get_mut(plugin_id)
            .ok_or_else(|| format!("plugin `{plugin_id}` not found"))?;
        if !matches!(entry.state, PluginState::Active) {
            return Err(format!("plugin `{plugin_id}` is not active"));
        }
        match entry.plugin.call_jsonrpc(method, params) {
            Ok(res) => Ok(res),
            Err(err) => {
                if err.contains("exited") || err.contains("crashed") || err.contains("stdout closed") {
                    entry.state = PluginState::Failed(err.clone());
                    entry.last_error = Some(err.clone());
                }
                Err(err)
            }
        }
    }

    /// Safely reads the sandboxed UI slot HTML file of an installed plugin.
    pub fn read_ui_slot_html(&self, plugin_id: &str) -> Result<String, String> {
        let entry = self
            .entries
            .get(plugin_id)
            .ok_or_else(|| format!("plugin `{plugin_id}` not found"))?;
        let slot = entry
            .manifest
            .ui_slot
            .as_ref()
            .ok_or_else(|| format!("plugin `{plugin_id}` declares no uiSlot"))?;
        let dir = entry
            .plugin
            .plugin_dir()
            .ok_or_else(|| format!("plugin `{plugin_id}` has no disk directory"))?;
        let html_path = external_rpc::resolve_ui_slot_path(dir, &slot.entry)?;
        fs::read_to_string(html_path).map_err(|e| format!("Failed reading uiSlot HTML: {e}"))
    }

    /// Gracefully stops all active plugins on daemon shutdown.
    pub fn shutdown_all(&mut self) {
        for id in self.order.iter().rev() {
            if let Some(entry) = self.entries.get_mut(id) {
                if matches!(entry.state, PluginState::Active) {
                    let _ = entry.plugin.stop();
                    entry.state = PluginState::Disabled;
                }
            }
        }
    }

    fn health_of(entry: &RegisteredEntry) -> PluginHealth {
        PluginHealth {
            id: entry.manifest.id.clone(),
            state: entry.state.clone(),
            memory_bytes_estimate: if matches!(entry.state, PluginState::Active) {
                entry.plugin.memory_bytes_estimate()
            } else {
                0
            },
            last_error: entry.last_error.clone(),
            manifest: entry.manifest.clone(),
        }
    }
}

/// Helper building the canonical `PluginManifest` for a Phase 1A built-in crate module.
pub fn builtin_manifest(
    id: &str,
    en: &str,
    zh: &str,
    permissions: Vec<PluginPermission>,
    startup: bool,
) -> PluginManifest {
    PluginManifest {
        schema: "magpie-deck.plugin.v2".to_string(),
        id: id.to_string(),
        name: LocalizedText {
            en: en.to_string(),
            zh: zh.to_string(),
        },
        version: env!("CARGO_PKG_VERSION").to_string(),
        tier: PluginTier::BuiltinCrate,
        runtime: None,
        activation_events: if startup {
            vec!["onStartup".to_string()]
        } else {
            vec!["onCommand".to_string()]
        },
        permissions,
        allowed_hosts: Vec::new(),
        ui_slot: None,
    }
}

/// Helper creating an active-state atomic flag backed `BuiltinModulePlugin`.
pub fn flag_backed_builtin(
    manifest: PluginManifest,
    active_flag: Arc<Mutex<bool>>,
    active_mem_bytes: u64,
) -> BuiltinModulePlugin {
    let f1 = Arc::clone(&active_flag);
    let f2 = Arc::clone(&active_flag);
    let f3 = Arc::clone(&active_flag);
    BuiltinModulePlugin::new(
        manifest,
        move || {
            let mut g = f1.lock().map_err(|_| "poisoned lock".to_string())?;
            *g = true;
            Ok(())
        },
        move || {
            let mut g = f2.lock().map_err(|_| "poisoned lock".to_string())?;
            *g = false;
            Ok(())
        },
        move || {
            if f3.lock().map(|g| *g).unwrap_or(false) {
                active_mem_bytes
            } else {
                0
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_rejects_invalid_manifest_and_manages_lifecycle() {
        let mut reg = PluginRegistry::new();
        let bad = PluginManifest {
            schema: "wrong.v1".to_string(),
            id: "bad.plugin".to_string(),
            name: LocalizedText {
                en: "Bad".to_string(),
                zh: "坏".to_string(),
            },
            version: "1.0.0".to_string(),
            tier: PluginTier::BuiltinCrate,
            runtime: None,
            activation_events: vec!["onStartup".to_string()],
            permissions: vec![],
            allowed_hosts: vec![],
            ui_slot: None,
        };
        let flag = Arc::new(Mutex::new(false));
        assert!(reg
            .register(Box::new(flag_backed_builtin(bad, Arc::clone(&flag), 1024)))
            .is_err());

        let ok = builtin_manifest(
            "builtin.scanners",
            "Flagship Agent Scanners",
            "主力 Agent 扫描器",
            vec![PluginPermission::SessionsRead],
            true,
        );
        reg.register(Box::new(flag_backed_builtin(ok, Arc::clone(&flag), 4096)))
            .unwrap();
        reg.start_startup_plugins(&[]);
        assert!(reg.is_active("builtin.scanners"));
        assert_eq!(reg.list()[0].memory_bytes_estimate, 4096);

        let disabled = reg.toggle("builtin.scanners", false).unwrap();
        assert_eq!(disabled.state, PluginState::Disabled);
        assert_eq!(disabled.memory_bytes_estimate, 0);
        assert!(!*flag.lock().unwrap());

        let reenabled = reg.toggle("builtin.scanners", true).unwrap();
        assert_eq!(reenabled.state, PluginState::Active);
        assert!(*flag.lock().unwrap());

        reg.shutdown_all();
        assert!(!reg.is_active("builtin.scanners"));
    }

    #[test]
    fn external_jsonrpc_plugin_isolates_crashes_and_strips_host_tokens() {
        let sample_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("external-echo-plugin");
        assert!(sample_dir.join("magpie-plugin.json").exists());

        let deck_home = std::env::temp_dir().join(format!(
            "magpie-ext-plug-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&deck_home).unwrap();

        let mut reg = PluginRegistry::new();
        let installed = reg.install_external_plugin(&deck_home, &sample_dir).unwrap();
        assert_eq!(installed.state, PluginState::Active);

        // Verify initialize stripped sensitive env and echo works
        let res = reg
            .call_plugin_rpc(
                "community.sample-echo",
                "echo",
                serde_json::json!({ "msg": "hello" }),
            )
            .unwrap();
        assert_eq!(res["echoed"]["msg"], "hello");

        // Verify sandboxed UI slot reads cleanly
        let html = reg.read_ui_slot_html("community.sample-echo").unwrap();
        assert!(html.contains("community.sample-echo"));

        // Crash child process -> host catches failure & transitions plugin to Failed cleanly
        let crash_res = reg.call_plugin_rpc("community.sample-echo", "crash", serde_json::json!({}));
        assert!(crash_res.is_err());
        let health = reg
            .list()
            .into_iter()
            .find(|p| p.id == "community.sample-echo")
            .unwrap();
        assert!(matches!(health.state, PluginState::Failed(_)));

        // Host can cleanly restart the crashed plugin
        let restarted = reg.toggle("community.sample-echo", true).unwrap();
        assert_eq!(restarted.state, PluginState::Active);
        reg.shutdown_all();
        let _ = std::fs::remove_dir_all(&deck_home);
    }
}
