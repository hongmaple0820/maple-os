use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

pub const PTY_RING_BYTES: usize = 2 * 1024 * 1024;

/// Fixed-capacity byte ring buffer tracking cumulative write offsets so terminal reconnects
/// never leak memory past `2 MiB`.
pub struct RingBuffer {
    buf: Vec<u8>,
    cap: usize,
    total_written: u64,
}

impl RingBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap.min(64 * 1024)),
            cap,
            total_written: 0,
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() || self.cap == 0 {
            return;
        }
        self.total_written = self.total_written.saturating_add(chunk.len() as u64);
        if chunk.len() >= self.cap {
            let tail = &chunk[chunk.len() - self.cap..];
            self.buf.clear();
            self.buf.extend_from_slice(tail);
            return;
        }
        let excess = self.buf.len() + chunk.len();
        if excess > self.cap {
            let drop_n = excess - self.cap;
            self.buf.drain(0..drop_n);
        }
        self.buf.extend_from_slice(chunk);
    }

    pub fn read_from(&self, offset: u64) -> (Vec<u8>, u64, bool) {
        let base = self.total_written.saturating_sub(self.buf.len() as u64);
        if offset >= self.total_written {
            return (Vec::new(), self.total_written, false);
        }
        let truncated = offset < base;
        let start = if truncated {
            0
        } else {
            (offset - base) as usize
        };
        (self.buf[start..].to_vec(), self.total_written, truncated)
    }

    pub fn buffered_len(&self) -> usize {
        self.buf.len()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySessionInfo {
    pub id: String,
    pub cwd: String,
    pub shell: String,
    pub cols: u16,
    pub rows: u16,
    pub buffered_bytes: usize,
    pub total_written: u64,
    pub alive: bool,
}

struct PtyHandle {
    id: String,
    cwd: String,
    shell: String,
    cols: u16,
    rows: u16,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    ring: Arc<Mutex<RingBuffer>>,
    tx: broadcast::Sender<Vec<u8>>,
    alive: Arc<Mutex<bool>>,
}

pub struct PtyManager {
    sessions: HashMap<String, PtyHandle>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
        }
    }

    pub fn spawn_pty(
        &mut self,
        cwd: &Path,
        cols: u16,
        rows: u16,
        shell_override: Option<&str>,
    ) -> Result<PtySessionInfo, String> {
        if !cwd.is_dir() {
            return Err(format!("PTY cwd does not exist: {}", cwd.display()));
        }
        let cols = cols.max(20);
        let rows = rows.max(6);
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("openpty failed: {e}"))?;

        let shell_bin = shell_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if cfg!(target_os = "windows") {
                    "powershell.exe".to_string()
                } else {
                    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
                }
            });

        let mut cmd = CommandBuilder::new(&shell_bin);
        if cfg!(target_os = "windows") && shell_bin.eq_ignore_ascii_case("powershell.exe") {
            cmd.arg("-NoLogo");
        }
        cmd.cwd(cwd);

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("spawn PTY shell `{shell_bin}` failed: {e}"))?;
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("PTY reader clone failed: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("PTY take_writer failed: {e}"))?;

        let id = format!("pty_{}", &Uuid::new_v4().simple().to_string()[..10]);
        let ring = Arc::new(Mutex::new(RingBuffer::new(PTY_RING_BYTES)));
        let (tx, _) = broadcast::channel::<Vec<u8>>(128);
        let alive = Arc::new(Mutex::new(true));

        let ring_bg = Arc::clone(&ring);
        let tx_bg = tx.clone();
        let alive_bg = Arc::clone(&alive);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let chunk = buf[..n].to_vec();
                        if let Ok(mut r) = ring_bg.lock() {
                            r.push(&chunk);
                        }
                        let _ = tx_bg.send(chunk);
                    }
                }
            }
            if let Ok(mut a) = alive_bg.lock() {
                *a = false;
            }
        });

        let info = PtySessionInfo {
            id: id.clone(),
            cwd: cwd.to_string_lossy().into_owned(),
            shell: shell_bin.clone(),
            cols,
            rows,
            buffered_bytes: 0,
            total_written: 0,
            alive: true,
        };
        self.sessions.insert(
            id,
            PtyHandle {
                id: info.id.clone(),
                cwd: info.cwd.clone(),
                shell: shell_bin,
                cols,
                rows,
                master: pair.master,
                writer,
                child,
                ring,
                tx,
                alive,
            },
        );
        Ok(info)
    }

    pub fn list(&self) -> Vec<PtySessionInfo> {
        self.sessions
            .values()
            .map(|h| {
                let (buffered, total) = h
                    .ring
                    .lock()
                    .map(|r| (r.buffered_len(), r.total_written))
                    .unwrap_or((0, 0));
                let alive = h.alive.lock().map(|a| *a).unwrap_or(false);
                PtySessionInfo {
                    id: h.id.clone(),
                    cwd: h.cwd.clone(),
                    shell: h.shell.clone(),
                    cols: h.cols,
                    rows: h.rows,
                    buffered_bytes: buffered,
                    total_written: total,
                    alive,
                }
            })
            .collect()
    }

    pub fn write_input(&mut self, id: &str, data: &[u8]) -> Result<(), String> {
        let h = self
            .sessions
            .get_mut(id)
            .ok_or_else(|| format!("PTY session `{id}` not found"))?;
        h.writer
            .write_all(data)
            .and_then(|_| h.writer.flush())
            .map_err(|e| format!("PTY write failed: {e}"))
    }

    pub fn resize(&mut self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let h = self
            .sessions
            .get_mut(id)
            .ok_or_else(|| format!("PTY session `{id}` not found"))?;
        let cols = cols.max(20);
        let rows = rows.max(6);
        h.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("PTY resize failed: {e}"))?;
        h.cols = cols;
        h.rows = rows;
        Ok(())
    }

    pub fn read_buffer(&self, id: &str, offset: u64) -> Result<(Vec<u8>, u64, bool), String> {
        let h = self
            .sessions
            .get(id)
            .ok_or_else(|| format!("PTY session `{id}` not found"))?;
        let guard = h.ring.lock().map_err(|_| "PTY ring lock poisoned".to_string())?;
        Ok(guard.read_from(offset))
    }

    pub fn subscribe(&self, id: &str) -> Result<broadcast::Receiver<Vec<u8>>, String> {
        let h = self
            .sessions
            .get(id)
            .ok_or_else(|| format!("PTY session `{id}` not found"))?;
        Ok(h.tx.subscribe())
    }

    pub fn kill(&mut self, id: &str) -> Result<(), String> {
        let mut h = self
            .sessions
            .remove(id)
            .ok_or_else(|| format!("PTY session `{id}` not found"))?;
        let _ = h.child.kill();
        Ok(())
    }

    pub fn kill_all(&mut self) {
        let ids: Vec<String> = self.sessions.keys().cloned().collect();
        for id in ids {
            let _ = self.kill(&id);
        }
    }

    pub fn total_buffered_bytes(&self) -> usize {
        self.sessions
            .values()
            .filter_map(|h| h.ring.lock().ok().map(|r| r.buffered_len()))
            .sum()
    }
}
