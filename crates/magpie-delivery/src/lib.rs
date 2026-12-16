pub mod channel;
pub mod claude;
pub mod codex;
pub mod opencode;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryOutcome {
    pub id: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_text: Option<String>,
}

/// Unified writeback router dispatching to real DSH/Claude/Codex/OpenCode channels.
#[derive(Debug, Clone)]
pub struct DeliveryRouter {
    pub home_dir: PathBuf,
    pub channel_dir: PathBuf,
}

impl DeliveryRouter {
    pub fn new(home_dir: PathBuf, channel_dir: PathBuf) -> Self {
        Self {
            home_dir,
            channel_dir,
        }
    }

    pub fn send_to_session(
        &self,
        client: &str,
        session_id: &str,
        text: &str,
        project_path: Option<&PathBuf>,
    ) -> DeliveryOutcome {
        let msg_id = format!("msg_{}", Uuid::new_v4().simple());
        match client {
            "claude" => {
                let now = channel::now_ms();
                if !claude::is_online(session_id, &self.channel_dir, now) {
                    return DeliveryOutcome {
                        id: msg_id,
                        state: "refused".to_string(),
                        session_id: Some(session_id.to_string()),
                        reason: Some("Claude session plugin check-in expired or not installed".to_string()),
                        response_text: None,
                    };
                }
                match claude::leave_claude_prompt(session_id, &msg_id, text, true, &self.channel_dir)
                {
                    Ok(()) => DeliveryOutcome {
                        id: msg_id,
                        state: "queued".to_string(),
                        session_id: Some(session_id.to_string()),
                        reason: None,
                        response_text: None,
                    },
                    Err(err) => DeliveryOutcome {
                        id: msg_id,
                        state: "refused".to_string(),
                        session_id: Some(session_id.to_string()),
                        reason: Some(err),
                        response_text: None,
                    },
                }
            }
            "codex" => match codex::queue_add(&self.home_dir, session_id, text, &msg_id) {
                Ok(_) => DeliveryOutcome {
                    id: msg_id,
                    state: "queued".to_string(),
                    session_id: Some(session_id.to_string()),
                    reason: None,
                    response_text: None,
                },
                Err(err) => DeliveryOutcome {
                    id: msg_id,
                    state: "refused".to_string(),
                    session_id: Some(session_id.to_string()),
                    reason: Some(err),
                    response_text: None,
                },
            },
            "dsh" => match channel::prompt_session(session_id, text, &self.channel_dir) {
                Ok(pid) => DeliveryOutcome {
                    id: pid,
                    state: "queued".to_string(),
                    session_id: Some(session_id.to_string()),
                    reason: None,
                    response_text: None,
                },
                Err(err) => DeliveryOutcome {
                    id: msg_id,
                    state: "refused".to_string(),
                    session_id: Some(session_id.to_string()),
                    reason: Some(err),
                    response_text: None,
                },
            },
            "opencode" => {
                match opencode::run_opencode_headless(
                    Some(session_id),
                    project_path.map(PathBuf::as_path),
                    text,
                ) {
                    Ok(stdout) => DeliveryOutcome {
                        id: msg_id,
                        state: "started".to_string(),
                        session_id: Some(session_id.to_string()),
                        reason: None,
                        response_text: (!stdout.trim().is_empty()).then_some(stdout),
                    },
                    Err(err) => DeliveryOutcome {
                        id: msg_id,
                        state: "refused".to_string(),
                        session_id: Some(session_id.to_string()),
                        reason: Some(err),
                        response_text: None,
                    },
                }
            }
            other => DeliveryOutcome {
                id: msg_id,
                state: "refused".to_string(),
                session_id: Some(session_id.to_string()),
                reason: Some(format!(
                    "client `{other}` is read-only monitored in Phase 1A (no writeback channel)"
                )),
                response_text: None,
            },
        }
    }

    pub fn start_session(
        &self,
        client: &str,
        folder: Option<&PathBuf>,
        text: &str,
    ) -> DeliveryOutcome {
        let msg_id = format!("msg_{}", Uuid::new_v4().simple());
        match client {
            "codex" => match codex::start_thread(
                &self.home_dir,
                folder.map(PathBuf::as_path),
                Some(text),
                &msg_id,
            ) {
                Ok(tid) => DeliveryOutcome {
                    id: msg_id,
                    state: "started".to_string(),
                    session_id: Some(tid),
                    reason: None,
                    response_text: None,
                },
                Err(err) => DeliveryOutcome {
                    id: msg_id,
                    state: "refused".to_string(),
                    session_id: None,
                    reason: Some(err),
                    response_text: None,
                },
            },
            "opencode" => match opencode::run_opencode_headless(
                None,
                folder.map(PathBuf::as_path),
                text,
            ) {
                Ok(stdout) => DeliveryOutcome {
                    id: msg_id,
                    state: "started".to_string(),
                    session_id: None,
                    reason: None,
                    response_text: (!stdout.trim().is_empty()).then_some(stdout),
                },
                Err(err) => DeliveryOutcome {
                    id: msg_id,
                    state: "refused".to_string(),
                    session_id: None,
                    reason: Some(err),
                    response_text: None,
                },
            },
            other => DeliveryOutcome {
                id: msg_id,
                state: "refused".to_string(),
                session_id: None,
                reason: Some(format!("start_session not supported for `{other}`")),
                response_text: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("magpie-deliv-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn claude_prompt_and_dsh_ask_answer_roundtrip() {
        let home = tmp("claude-dsh");
        let ch = home.join(".magpie-agents").join("channel");
        fs::create_dir_all(ch.join("sessions")).unwrap();
        fs::create_dir_all(ch.join("asks")).unwrap();

        let now = channel::now_ms();
        fs::write(ch.join("sessions").join("cc_1.json"), format!(r#"{{"at":{now}}}"#)).unwrap();

        let router = DeliveryRouter::new(home.clone(), ch.clone());
        let out = router.send_to_session("claude", "cc_1", "Run cargo test", None);
        assert_eq!(out.state, "queued");
        let queued_file = ch.join("prompts").join("cc_1").join(format!("{}.json", out.id));
        assert!(queued_file.exists());

        // DSH ask -> answer writeback
        fs::write(
            ch.join("asks").join("ask_99.json"),
            r#"{"id":"ask_99","kind":"approval","sessionId":"dsh-1","at":1792000000000,"toolName":"Bash","arguments":"ls"}"#,
        )
        .unwrap();
        let pending = channel::pending_asks(&ch);
        assert_eq!(pending.len(), 1);
        channel::answer_ask("ask_99", &json!("allowed-once"), &ch).unwrap();
        let written: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(ch.join("asks").join("ask_99.answer")).unwrap())
                .unwrap();
        assert_eq!(written["value"], "allowed-once");

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn codex_mock_stdio_app_server_roundtrip() {
        let home = tmp("codex-stdio");
        let script = home.join("mock_codex.mjs");
        fs::write(
            &script,
            r#"
import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.method === 'initialize') {
    process.stdout.write(JSON.stringify({ id: msg.id, result: { ok: true } }) + '\n');
  } else if (msg.method === 'thread/queue/add') {
    process.stdout.write(JSON.stringify({ id: msg.id, result: { queuedSubmission: { id: msg.params.clientUserMessageId } } }) + '\n');
  }
});
"#,
        )
        .unwrap();

        // Point MAGPIE_AGENTS_CODEX_CMD at our real Node mock stdio app-server
        let prev = std::env::var_os("MAGPIE_AGENTS_CODEX_CMD");
        std::env::set_var(
            "MAGPIE_AGENTS_CODEX_CMD",
            format!("node {}", script.to_string_lossy()),
        );
        let res = codex::queue_add(&home, "thread-42", "Proceed with Wave 1A", "msg-42");
        match prev {
            Some(v) => std::env::set_var("MAGPIE_AGENTS_CODEX_CMD", v),
            None => std::env::remove_var("MAGPIE_AGENTS_CODEX_CMD"),
        }
        let val = res.expect("codex stdio queue_add should succeed");
        assert_eq!(val["queuedSubmission"]["id"], "msg-42");

        let _ = fs::remove_dir_all(&home);
    }
}
