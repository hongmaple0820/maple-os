use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const DEADLINE: Duration = Duration::from_secs(25);

fn codex_command() -> Vec<String> {
    std::env::var("MAGPIE_AGENTS_CODEX_CMD")
        .unwrap_or_else(|_| "codex".to_string())
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

pub fn codex_home(home_dir: &Path) -> PathBuf {
    if std::env::var_os("MAGPIE_AGENTS_HOME").is_some() {
        return home_dir.join(".codex");
    }
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir.join(".codex"))
}

fn app_server_session(
    home_dir: &Path,
    requests: &[(&str, Value)],
) -> Result<Vec<Value>, String> {
    let cmd_parts = codex_command();
    let Some((bin, base_args)) = cmd_parts.split_first() else {
        return Err("empty codex command".to_string());
    };

    let mut child = Command::new(bin)
        .args(base_args)
        .args(["app-server", "--listen", "stdio://"])
        .env("CODEX_HOME", codex_home(home_dir))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Codex app-server could not start: {e}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "missing stdin pipe".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdout pipe".to_string())?;

    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    if tx.send(Ok(l)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    break;
                }
            }
        }
    });

    let init = json!({
        "id": 1,
        "method": "initialize",
        "params": {
            "clientInfo": {
                "name": "magpie-deck",
                "title": "magpie-deck",
                "version": env!("CARGO_PKG_VERSION")
            }
        }
    });
    writeln!(stdin, "{init}").map_err(|e| format!("stdin write failed: {e}"))?;
    let _ = stdin.flush();

    let deadline = Instant::now() + DEADLINE;
    let mut dispatched = false;
    let mut expected_ids: Vec<usize> = vec![1];
    let mut answers: Vec<(usize, Value)> = Vec::new();

    let result = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break Err("Codex app-server timed out".to_string());
        }
        match rx.recv_timeout(remaining) {
            Ok(Ok(line)) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                let Some(id) = msg.get("id").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                    continue;
                };
                if let Some(err_obj) = msg.get("error") {
                    let m = err_obj
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("error");
                    break Err(format!("Codex app-server: {m}"));
                }
                let Some(res) = msg.get("result") else {
                    continue;
                };
                answers.push((id, res.clone()));
                expected_ids.retain(|&x| x != id);

                if id == 1 && !dispatched {
                    let _ = writeln!(stdin, "{}", json!({ "method": "initialized" }));
                    for (idx, (method, params)) in requests.iter().enumerate() {
                        let req_id = idx + 2;
                        expected_ids.push(req_id);
                        let req = json!({
                            "id": req_id,
                            "method": method,
                            "params": params
                        });
                        writeln!(stdin, "{req}")
                            .map_err(|e| format!("stdin write failed: {e}"))?;
                    }
                    let _ = stdin.flush();
                    dispatched = true;
                }

                if dispatched && expected_ids.is_empty() {
                    answers.sort_by_key(|(id, _)| *id);
                    break Ok(answers.into_iter().map(|(_, v)| v).collect());
                }
            }
            Ok(Err(e)) => break Err(format!("Codex app-server read error: {e}")),
            Err(_) => break Err("Codex app-server timed out".to_string()),
        }
    };

    let _ = child.kill();
    let _ = child.wait();
    result
}

/// Enqueues text into an existing Codex thread via `thread/queue/add`.
pub fn queue_add(
    home_dir: &Path,
    thread_id: &str,
    text: &str,
    client_message_id: &str,
) -> Result<Value, String> {
    let answers = app_server_session(
        home_dir,
        &[(
            "thread/queue/add",
            json!({
                "threadId": thread_id,
                "clientUserMessageId": client_message_id,
                "input": [{ "type": "text", "text": text, "text_elements": [] }]
            }),
        )],
    )?;
    let add_res = answers.into_iter().nth(1).unwrap_or(Value::Null);
    Ok(add_res)
}

/// Starts a new Codex thread and optionally enqueues the first user message.
pub fn start_thread(
    home_dir: &Path,
    cwd: Option<&Path>,
    first_text: Option<&str>,
    client_message_id: &str,
) -> Result<String, String> {
    let cwd_str = cwd
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let answers = app_server_session(
        home_dir,
        &[(
            "thread/start",
            json!({
                "cwd": cwd_str,
                "ephemeral": false
            }),
        )],
    )?;
    let start_res = answers.into_iter().nth(1).unwrap_or(Value::Null);
    let thread_id = start_res
        .pointer("/thread/id")
        .or_else(|| start_res.get("threadId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Codex thread/start did not return thread id".to_string())?
        .to_string();

    if let Some(text) = first_text.filter(|t| !t.trim().is_empty()) {
        let _ = queue_add(home_dir, &thread_id, text, client_message_id)?;
    }
    Ok(thread_id)
}
