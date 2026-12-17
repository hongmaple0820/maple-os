pub mod git_ops;
pub mod launcher;
pub mod pty;
pub mod supervisor;

use std::sync::{Arc, Mutex};

use magpie_contracts::plugin::{LocalizedText, PluginManifest, PluginPermission, PluginTier};
use magpie_plugin_host::DeckPlugin;
use pty::PtyManager;

/// On-demand lazy Workbench runtime: `Option<PtyManager>` stays `None` until explicitly opened,
/// ensuring 0 byte memory footprint at idle startup.
#[derive(Default)]
pub struct WorkbenchState {
    runtime: Option<PtyManager>,
}

impl WorkbenchState {
    pub fn is_active(&self) -> bool {
        self.runtime.is_some()
    }

    pub fn activate(&mut self) {
        if self.runtime.is_none() {
            self.runtime = Some(PtyManager::new());
        }
    }

    pub fn deactivate(&mut self) {
        if let Some(mut pty) = self.runtime.take() {
            pty.kill_all();
        }
    }

    pub fn memory_bytes(&self) -> u64 {
        let Some(ref pty) = self.runtime else {
            return 0;
        };
        let pty_count = pty.list().len() as u64;
        let ring = pty.total_buffered_bytes() as u64;
        2_000_000 + pty_count * 512_000 + ring
    }

    pub fn runtime_mut(&mut self) -> Result<&mut PtyManager, String> {
        self.runtime
            .as_mut()
            .ok_or_else(|| "T3 Workbench is inactive — call /api/workbench/activate first".to_string())
    }

    pub fn runtime(&self) -> Result<&PtyManager, String> {
        self.runtime
            .as_ref()
            .ok_or_else(|| "T3 Workbench is inactive — call /api/workbench/activate first".to_string())
    }
}

pub struct LazyWorkbenchPlugin {
    state: Arc<Mutex<WorkbenchState>>,
}

impl LazyWorkbenchPlugin {
    pub fn new(state: Arc<Mutex<WorkbenchState>>) -> Self {
        Self { state }
    }
}

impl DeckPlugin for LazyWorkbenchPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest {
            schema: "magpie-deck.plugin.v2".to_string(),
            id: "builtin.workbench".to_string(),
            name: LocalizedText {
                en: "T3 Lazy Workbench (PTY / Worktree / Hidden Checkpoints)".to_string(),
                zh: "T3 按需工作台 (真终端 / 并发舱 / 隐藏检查点)".to_string(),
            },
            version: env!("CARGO_PKG_VERSION").to_string(),
            tier: PluginTier::BuiltinCrate,
            runtime: None,
            activation_events: vec!["onCommand:workbench.open".to_string()],
            permissions: vec![PluginPermission::SessionsRead],
            allowed_hosts: Vec::new(),
            ui_slot: None,
        }
    }

    fn start(&mut self) -> Result<(), String> {
        self.state
            .lock()
            .map_err(|_| "workbench state poisoned".to_string())?
            .activate();
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        self.state
            .lock()
            .map_err(|_| "workbench state poisoned".to_string())?
            .deactivate();
        Ok(())
    }

    fn memory_bytes_estimate(&self) -> u64 {
        self.state.lock().map(|s| s.memory_bytes()).unwrap_or(0)
    }
}
