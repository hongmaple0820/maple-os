use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use magpie_contracts::domain::AgentInstanceRecord;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::launcher::{
    build_launch_spec_with_options, interrupt_pid, resolve_cli_binary,
};
use crate::pty::RingBuffer;

pub const SUPERVISOR_LOG_RING_BYTES: usize = 512 * 1024;
const MAX_DISK_LOG_BYTES: u64 = 1024 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupervisedLogChunk {
    pub instance_id: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub offset: u64,
    pub next_offset: u64,
    pub truncated: bool,
    pub chunk: String,
}

#[derive(Debug, Clone)]
pub struct SupervisedLaunchSpec {
    pub device_id: String,
    pub definition_id: Option<String>,
    pub project_id: Option<String>,
    pub client: String,
    pub cwd: PathBuf,
    pub prompt: String,
    pub resume_session_id: Option<String>,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub system_notes: Option<String>,
}

struct SharedInstanceState {
    record: AgentInstanceRecord,
    stop_requested: bool,
}

struct SupervisedEntry {
    shared: Arc<Mutex<SharedInstanceState>>,
    ring: Arc<Mutex<RingBuffer>>,
    child: Arc<Mutex<Child>>,
    launch_spec: Option<SupervisedLaunchSpec>,
    log_path: Option<PathBuf>,
}

/// Supervised child-process manager for Agent CLI instances.
///
/// Captures `stdout` + `stderr` into a bounded 512 KiB `RingBuffer` (plus optional disk log),
/// never drops `Child` handles, monitors process exit, and terminates process trees on stop/Drop.
#[derive(Default)]
pub struct AgentSupervisor {
    instances: HashMap<String, SupervisedEntry>,
    order: Vec<String>,
    log_dir: Option<PathBuf>,
}

impl AgentSupervisor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_log_dir(log_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&log_dir);
        Self {
            instances: HashMap::new(),
            order: Vec::new(),
            log_dir: Some(log_dir),
        }
    }

    pub fn set_log_dir(&mut self, log_dir: PathBuf) {
        let _ = fs::create_dir_all(&log_dir);
        self.log_dir = Some(log_dir);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_cli(
        &mut self,
        device_id: &str,
        definition_id: Option<String>,
        project_id: Option<String>,
        client: &str,
        cwd: &Path,
        prompt: &str,
        resume_session_id: Option<&str>,
    ) -> Result<AgentInstanceRecord, String> {
        self.spawn_cli_with_options(
            device_id,
            definition_id,
            project_id,
            client,
            cwd,
            prompt,
            resume_session_id,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_cli_with_options(
        &mut self,
        device_id: &str,
        definition_id: Option<String>,
        project_id: Option<String>,
        client: &str,
        cwd: &Path,
        prompt: &str,
        resume_session_id: Option<&str>,
        model: Option<String>,
        reasoning_effort: Option<String>,
        system_notes: Option<String>,
    ) -> Result<AgentInstanceRecord, String> {
        let spec = build_launch_spec_with_options(
            client,
            cwd,
            prompt,
            resume_session_id,
            model.as_deref(),
            reasoning_effort.as_deref(),
            system_notes.as_deref(),
        )?;
        let launch_meta = SupervisedLaunchSpec {
            device_id: device_id.to_string(),
            definition_id: definition_id.clone(),
            project_id: project_id.clone(),
            client: spec.client.clone(),
            cwd: cwd.to_path_buf(),
            prompt: prompt.to_string(),
            resume_session_id: resume_session_id.map(str::to_string),
            model: model.clone(),
            reasoning_effort: reasoning_effort.clone(),
            system_notes,
        };
        self.spawn_internal(
            device_id,
            definition_id,
            project_id,
            &spec.client,
            model,
            reasoning_effort,
            resume_session_id.map(str::to_string),
            cwd,
            &spec.binary,
            &spec.args,
            Some(launch_meta),
        )
    }

    pub fn spawn_command_for_test(
        &mut self,
        device_id: &str,
        client: &str,
        cwd: &Path,
        binary: &str,
        args: &[String],
    ) -> Result<AgentInstanceRecord, String> {
        self.spawn_internal(
            device_id,
            None,
            None,
            client,
            None,
            None,
            None,
            cwd,
            binary,
            args,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_internal(
        &mut self,
        device_id: &str,
        definition_id: Option<String>,
        project_id: Option<String>,
        client: &str,
        model: Option<String>,
        reasoning_effort: Option<String>,
        session_id: Option<String>,
        cwd: &Path,
        binary: &str,
        args: &[String],
        launch_spec: Option<SupervisedLaunchSpec>,
    ) -> Result<AgentInstanceRecord, String> {
        if !cwd.is_dir() {
            return Err(format!("launch cwd does not exist: {}", cwd.display()));
        }

        let resolved_bin = resolve_cli_binary(binary).unwrap_or_else(|| PathBuf::from(binary));
        let mut cmd = Command::new(&resolved_bin);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn `{binary}`: {e}"))?;
        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let id = format!("inst_{}", &Uuid::new_v4().simple().to_string()[..12]);
        let started_at = now_ms();
        let record = AgentInstanceRecord {
            id: id.clone(),
            definition_id,
            project_id,
            device_id: device_id.to_string(),
            client: client.to_string(),
            model,
            reasoning_effort,
            session_id,
            worktree_path: cwd.to_string_lossy().into_owned(),
            pid: Some(pid),
            pty_id: None,
            status: "running".to_string(),
            exit_code: None,
            started_at,
            updated_at: started_at,
            last_heartbeat_at: started_at,
        };

        let log_path = self.log_dir.as_ref().map(|d| d.join(format!("{id}.log")));
        let shared = Arc::new(Mutex::new(SharedInstanceState {
            record: record.clone(),
            stop_requested: false,
        }));
        let ring = Arc::new(Mutex::new(RingBuffer::new(SUPERVISOR_LOG_RING_BYTES)));
        let child_arc = Arc::new(Mutex::new(child));

        let out_handle = stdout.map(|s| {
            spawn_pipe_reader(
                s,
                Arc::clone(&ring),
                Arc::clone(&shared),
                log_path.clone(),
            )
        });
        let err_handle = stderr.map(|s| {
            spawn_pipe_reader(
                s,
                Arc::clone(&ring),
                Arc::clone(&shared),
                log_path.clone(),
            )
        });

        let monitor_shared = Arc::clone(&shared);
        let monitor_child = Arc::clone(&child_arc);
        thread::spawn(move || {
            let mut out_handle = out_handle;
            let mut err_handle = err_handle;
            loop {
                {
                    let Ok(guard) = monitor_shared.lock() else {
                        break;
                    };
                    if guard.stop_requested || guard.record.status != "running" {
                        break;
                    }
                }

                let wait_res = {
                    let Ok(mut ch) = monitor_child.lock() else {
                        break;
                    };
                    ch.try_wait()
                };

                match wait_res {
                    Ok(Some(status)) => {
                        if let Some(h) = out_handle.take() {
                            let _ = h.join();
                        }
                        if let Some(h) = err_handle.take() {
                            let _ = h.join();
                        }
                        if let Ok(mut guard) = monitor_shared.lock() {
                            if !guard.stop_requested && guard.record.status == "running" {
                                guard.record.status = if status.success() {
                                    "exited".to_string()
                                } else {
                                    "errored".to_string()
                                };
                                guard.record.exit_code = status.code();
                                let t = now_ms();
                                guard.record.updated_at = t;
                                guard.record.last_heartbeat_at = t;
                            }
                        }
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(20)),
                    Err(_) => {
                        if let Ok(mut guard) = monitor_shared.lock() {
                            if !guard.stop_requested && guard.record.status == "running" {
                                guard.record.status = "errored".to_string();
                                guard.record.updated_at = now_ms();
                            }
                        }
                        break;
                    }
                }
            }
        });

        self.order.push(id.clone());
        self.instances.insert(
            id,
            SupervisedEntry {
                shared,
                ring,
                child: child_arc,
                launch_spec,
                log_path,
            },
        );
        Ok(record)
    }

    pub fn list(&self) -> Vec<AgentInstanceRecord> {
        let mut out = Vec::with_capacity(self.order.len());
        for id in self.order.iter().rev() {
            if let Some(entry) = self.instances.get(id) {
                if let Ok(g) = entry.shared.lock() {
                    out.push(g.record.clone());
                }
            }
        }
        out
    }

    pub fn get(&self, id: &str) -> Option<AgentInstanceRecord> {
        self.instances
            .get(id)
            .and_then(|e| e.shared.lock().ok().map(|g| g.record.clone()))
    }

    pub fn read_logs(&self, id: &str, offset: u64) -> Result<SupervisedLogChunk, String> {
        if let Some(entry) = self.instances.get(id) {
            let (status, exit_code) = {
                let g = entry
                    .shared
                    .lock()
                    .map_err(|_| "instance state poisoned".to_string())?;
                (g.record.status.clone(), g.record.exit_code)
            };
            let ring = entry
                .ring
                .lock()
                .map_err(|_| "instance log ring poisoned".to_string())?;
            let (bytes, next_offset, truncated) = ring.read_from(offset);
            let chunk = String::from_utf8_lossy(&bytes).into_owned();
            return Ok(SupervisedLogChunk {
                instance_id: id.to_string(),
                status,
                exit_code,
                offset,
                next_offset,
                truncated,
                chunk,
            });
        }
        Err(format!("agent instance `{id}` not found"))
    }

    pub fn read_persisted_logs(
        &self,
        id: &str,
        status: &str,
        exit_code: Option<i32>,
        offset: u64,
    ) -> Option<SupervisedLogChunk> {
        let dir = self.log_dir.as_ref()?;
        let path = dir.join(format!("{id}.log"));
        let bytes = fs::read(path).ok()?;
        let start = (offset as usize).min(bytes.len());
        let chunk = String::from_utf8_lossy(&bytes[start..]).into_owned();
        Some(SupervisedLogChunk {
            instance_id: id.to_string(),
            status: status.to_string(),
            exit_code,
            offset: start as u64,
            next_offset: bytes.len() as u64,
            truncated: false,
            chunk,
        })
    }

    pub fn stop(&mut self, id: &str) -> Result<AgentInstanceRecord, String> {
        let entry = self
            .instances
            .get(id)
            .ok_or_else(|| format!("agent instance `{id}` not found"))?;

        let (already_done, pid) = entry
            .shared
            .lock()
            .map(|mut g| {
                let p = g.record.pid;
                if g.record.status == "running" {
                    g.stop_requested = true;
                    (false, p)
                } else {
                    (true, p)
                }
            })
            .unwrap_or((true, None));

        if !already_done {
            let mut exit_code = None;
            if let Ok(mut ch) = entry.child.lock() {
                if let Ok(None) = ch.try_wait() {
                    if let Some(pid_val) = pid {
                        let _ = interrupt_pid(pid_val);
                    }
                    let _ = ch.kill();
                }
                if let Ok(status) = ch.wait() {
                    exit_code = status.code();
                }
            }
            if let Ok(mut g) = entry.shared.lock() {
                g.record.status = "stopped".to_string();
                g.record.exit_code = exit_code;
                let t = now_ms();
                g.record.updated_at = t;
                g.record.last_heartbeat_at = t;
            }
        }

        entry
            .shared
            .lock()
            .map(|g| g.record.clone())
            .map_err(|_| "instance state poisoned".to_string())
    }

    pub fn restart(
        &mut self,
        id: &str,
        model_override: Option<String>,
        prompt_override: Option<String>,
    ) -> Result<AgentInstanceRecord, String> {
        let spec = self
            .instances
            .get(id)
            .and_then(|e| e.launch_spec.clone())
            .ok_or_else(|| format!("instance `{id}` has no launch spec to restart"))?;
        let _ = self.stop(id);
        let next_model = model_override.or(spec.model);
        let next_prompt = prompt_override
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(spec.prompt);
        self.spawn_cli_with_options(
            &spec.device_id,
            spec.definition_id,
            spec.project_id,
            &spec.client,
            &spec.cwd,
            &next_prompt,
            spec.resume_session_id.as_deref(),
            next_model,
            spec.reasoning_effort,
            spec.system_notes,
        )
    }

    pub fn send_followup(
        &mut self,
        id: &str,
        prompt: &str,
        model_override: Option<String>,
    ) -> Result<AgentInstanceRecord, String> {
        let spec = self
            .instances
            .get(id)
            .and_then(|e| e.launch_spec.clone())
            .ok_or_else(|| format!("instance `{id}` has no launch spec for follow-up"))?;
        let clean = prompt.trim();
        if clean.is_empty() {
            return Err("follow-up prompt must not be empty".to_string());
        }
        let next_model = model_override.or(spec.model);
        self.spawn_cli_with_options(
            &spec.device_id,
            spec.definition_id,
            spec.project_id,
            &spec.client,
            &spec.cwd,
            clean,
            spec.resume_session_id.as_deref(),
            next_model,
            spec.reasoning_effort,
            spec.system_notes,
        )
    }

    pub fn log_path_for(&self, id: &str) -> Option<PathBuf> {
        self.instances
            .get(id)
            .and_then(|e| e.log_path.clone())
            .or_else(|| self.log_dir.as_ref().map(|d| d.join(format!("{id}.log"))))
    }

    pub fn stop_all(&mut self) {
        let ids: Vec<String> = self.order.clone();
        for id in ids {
            let _ = self.stop(&id);
        }
    }
}

impl Drop for AgentSupervisor {
    fn drop(&mut self) {
        self.stop_all();
    }
}

fn spawn_pipe_reader<R: Read + Send + 'static>(
    mut reader: R,
    ring: Arc<Mutex<RingBuffer>>,
    shared: Arc<Mutex<SharedInstanceState>>,
    log_path: Option<PathBuf>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut written_disk: u64 = 0;
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut r) = ring.lock() {
                        r.push(&buf[..n]);
                    }
                    if let Some(ref lp) = log_path {
                        if written_disk < MAX_DISK_LOG_BYTES {
                            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(lp) {
                                let _ = f.write_all(&buf[..n]);
                                written_disk = written_disk.saturating_add(n as u64);
                            }
                        }
                    }
                    if let Ok(mut g) = shared.lock() {
                        let t = now_ms();
                        g.record.last_heartbeat_at = t;
                        g.record.updated_at = t;
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn tmp_cwd(label: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("magpie-sup-{label}-{}", now_ms()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn captures_stdout_and_transitions_running_to_exited() {
        let cwd = tmp_cwd("stdout");
        let log_dir = cwd.join("logs");
        let mut sup = AgentSupervisor::with_log_dir(log_dir.clone());
        let args = vec![
            "-e".to_string(),
            "console.log('SUPERVISOR_STDOUT_OK'); console.error('SUPERVISOR_STDERR_OK');".to_string(),
        ];
        let rec = sup
            .spawn_command_for_test("dev_1", "node", &cwd, "node", &args)
            .expect("spawn test command");
        assert_eq!(rec.status, "running");
        assert!(rec.pid.is_some());

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut final_rec = rec.clone();
        while std::time::Instant::now() < deadline {
            if let Some(cur) = sup.get(&rec.id) {
                final_rec = cur.clone();
                if cur.status != "running" {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }

        assert_eq!(final_rec.status, "exited");
        assert_eq!(final_rec.exit_code, Some(0));

        let logs = sup.read_logs(&rec.id, 0).expect("read_logs");
        assert!(
            logs.chunk.contains("SUPERVISOR_STDOUT_OK"),
            "missing stdout in chunk: {}",
            logs.chunk
        );
        assert!(
            logs.chunk.contains("SUPERVISOR_STDERR_OK"),
            "missing stderr in chunk: {}",
            logs.chunk
        );
        let persisted = sup
            .read_persisted_logs(&rec.id, &final_rec.status, final_rec.exit_code, 0)
            .expect("persisted log on disk");
        assert!(persisted.chunk.contains("SUPERVISOR_STDOUT_OK"));

        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn stop_terminates_long_running_process() {
        let cwd = tmp_cwd("stop");
        let mut sup = AgentSupervisor::new();
        let args = vec![
            "-e".to_string(),
            "console.log('ALIVE'); setInterval(() => {}, 1000);".to_string(),
        ];
        let rec = sup
            .spawn_command_for_test("dev_1", "node", &cwd, "node", &args)
            .expect("spawn long-running node");
        assert_eq!(rec.status, "running");

        thread::sleep(Duration::from_millis(120));
        let stopped = sup.stop(&rec.id).expect("stop instance");
        assert_eq!(stopped.status, "stopped");
        assert_eq!(sup.get(&rec.id).unwrap().status, "stopped");

        let _ = fs::remove_dir_all(&cwd);
    }
}
