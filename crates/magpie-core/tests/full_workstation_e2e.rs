use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use magpie_core::server::{start_daemon, DaemonConfig};
use magpie_mesh::{OutboxEntry, OutboxKind};
use rusqlite::Connection;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-full-e2e-{label}-{nanos}"));
    fs::create_dir_all(&p).unwrap();
    p
}

async fn http_call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    if !payload.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    req.push_str(&payload);

    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw);
    let (head, body_part) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let json_val: Value = serde_json::from_str(body_part.trim()).unwrap_or(Value::Null);
    (status, json_val)
}

#[tokio::test]
async fn full_workstation_phases_2_through_5_e2e() {
    let root = tmp_dir("all");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    // Seed a canonical skill under .agents/skills/demo-skill/SKILL.md
    let skill_dir = agents_home.join(".agents").join("skills").join("demo-skill");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: \"Demo Skill\"\ndescription: \"End-to-end discovery stub verification.\"\nversion: \"1.2.3\"\n---\n\n# Demo Skill\n",
    )
    .unwrap();

    let cfg = DaemonConfig {
        deck_home: deck_home.clone(),
        agents_home: agents_home.clone(),
        http_port: 0,
        environment_id: "env_e2e_full".to_string(),
        host_name: "FULL-E2E-HOST".to_string(),
    };
    let daemon = start_daemon(cfg).await.expect("start_daemon");
    let port = daemon.port;
    let tok = daemon.token.clone();

    // ---- 1. Phase 2: Collaboration Orchestrator ----
    let (tpl_st, tpl_json) = http_call(port, "GET", "/api/collab/templates", Some(&tok), None).await;
    assert_eq!(tpl_st, 200);
    assert_eq!(tpl_json["templates"].as_array().unwrap().len(), 6);

    // Cycle rejection (400 DAG_CYCLE_DETECTED)
    let (cyc_st, cyc_json) = http_call(
        port,
        "POST",
        "/api/collab/runs",
        Some(&tok),
        Some(json!({
            "projectId": "proj_1",
            "objective": "Reject cycle",
            "mode": "planner_exec",
            "tasks": [
                { "key": "a", "title": "Task A", "specMd": "A", "role": "planner", "deps": ["b"] },
                { "key": "b", "title": "Task B", "specMd": "B", "role": "worker", "deps": ["a"] }
            ]
        })),
    )
    .await;
    assert_eq!(cyc_st, 400);
    assert_eq!(cyc_json["code"], "DAG_CYCLE_DETECTED");

    // Valid 2-task DAG run
    let (cr_st, cr_json) = http_call(
        port,
        "POST",
        "/api/collab/runs",
        Some(&tok),
        Some(json!({
            "projectId": "proj_1",
            "objective": "Ship Phase 2-5",
            "mode": "planner_exec",
            "maxConcurrency": 2,
            "tasks": [
                { "key": "plan", "title": "Plan work", "specMd": "Draft plan", "role": "claude", "deps": [] },
                { "key": "exec", "title": "Execute work", "specMd": "Run impl", "role": "codex", "deps": ["plan"] }
            ]
        })),
    )
    .await;
    assert_eq!(cr_st, 200);
    let run_id = cr_json["snapshot"]["run"]["id"].as_str().unwrap().to_string();
    let tasks = cr_json["snapshot"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    let plan_id = tasks
        .iter()
        .find(|t| t["title"] == "Plan work")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let exec_id = tasks
        .iter()
        .find(|t| t["title"] == "Execute work")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // List runs + get run
    let (lr_st, lr_json) = http_call(port, "GET", "/api/collab/runs", Some(&tok), None).await;
    assert_eq!(lr_st, 200);
    assert_eq!(lr_json["runs"].as_array().unwrap().len(), 1);
    let (gr_st, _) = http_call(port, "GET", &format!("/api/collab/runs/{run_id}"), Some(&tok), None).await;
    assert_eq!(gr_st, 200);

    // Dispatch ready task -> triggers paper plane on /api/pets/state
    let (dp_st, dp_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/runs/{run_id}/dispatch"),
        Some(&tok),
        Some(json!({ "instanceId": "inst_claude_1" })),
    )
    .await;
    assert_eq!(dp_st, 200);
    assert_eq!(dp_json["dispatched"].as_array().unwrap().len(), 1);

    let (ps_st, ps_json) = http_call(port, "GET", "/api/pets/state", Some(&tok), None).await;
    assert_eq!(ps_st, 200);
    assert!(!ps_json["activePlanes"].as_array().unwrap().is_empty());

    // Post actor message
    let (msg_st, msg_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/runs/{run_id}/messages"),
        Some(&tok),
        Some(json!({
            "fromActor": "claude",
            "toTarget": "codex",
            "kind": "handoff",
            "body": "Plan drafted, standing by for gate"
        })),
    )
    .await;
    assert_eq!(msg_st, 200);
    assert_eq!(msg_json["message"]["kind"], "handoff");

    // DecisionGate: open -> 409 conflict -> approve
    let (og_st, og_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/runs/{run_id}/gates"),
        Some(&tok),
        Some(json!({
            "taskId": plan_id,
            "title": "Approve architecture",
            "summary": "Review plan before execution",
            "riskLevel": "medium"
        })),
    )
    .await;
    assert_eq!(og_st, 200);
    let gate_id = og_json["gate"]["id"].as_str().unwrap().to_string();
    let gate_fence = og_json["gate"]["fenceToken"].as_u64().unwrap();

    let (fc_st, fc_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/gates/{gate_id}/decide"),
        Some(&tok),
        Some(json!({ "fenceToken": gate_fence + 10, "approved": true })),
    )
    .await;
    assert_eq!(fc_st, 409);
    assert_eq!(fc_json["code"], "FENCE_CONFLICT");

    let (dg_st, dg_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/gates/{gate_id}/decide"),
        Some(&tok),
        Some(json!({ "fenceToken": gate_fence, "approved": true, "note": "Looks good" })),
    )
    .await;
    assert_eq!(dg_st, 200);
    assert_eq!(dg_json["gate"]["status"], "approved");

    // Complete plan -> exec becomes ready -> fail & retry exec -> dispatch & complete -> converged!
    let (cp_st, cp_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/tasks/{plan_id}/complete"),
        Some(&tok),
        Some(json!({ "artifactSummary": "plan.md" })),
    )
    .await;
    assert_eq!(cp_st, 200);
    assert_eq!(cp_json["snapshot"]["convergence"]["completed"], 1);

    let (fl_st, _) = http_call(
        port,
        "POST",
        &format!("/api/collab/tasks/{exec_id}/fail"),
        Some(&tok),
        Some(json!({ "reason": "transient error" })),
    )
    .await;
    assert_eq!(fl_st, 200);

    let (rt_st, _) = http_call(
        port,
        "POST",
        &format!("/api/collab/tasks/{exec_id}/retry"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(rt_st, 200);

    let (dp2_st, dp2_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/runs/{run_id}/dispatch"),
        Some(&tok),
        Some(json!({ "instanceId": "inst_codex_1" })),
    )
    .await;
    assert_eq!(dp2_st, 200);
    assert_eq!(dp2_json["dispatched"].as_array().unwrap().len(), 1);

    let (ce_st, ce_json) = http_call(
        port,
        "POST",
        &format!("/api/collab/tasks/{exec_id}/complete"),
        Some(&tok),
        Some(json!({ "artifactSummary": "merged" })),
    )
    .await;
    assert_eq!(ce_st, 200);
    assert_eq!(ce_json["snapshot"]["convergence"]["converged"], true);
    assert_eq!(ce_json["snapshot"]["run"]["status"], "completed");

    // ---- 2. Phase 3: Bots & Automations ----
    let (lb_st, lb_json) = http_call(port, "GET", "/api/bots", Some(&tok), None).await;
    assert_eq!(lb_st, 200);
    assert!(lb_json["bots"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == "magpie-steward"));

    let (sb_st, sb_json) = http_call(
        port,
        "POST",
        "/api/bots",
        Some(&tok),
        Some(json!({
            "id": "qa-steward",
            "name": "QA Steward",
            "role": "reviewer",
            "channels": ["wecom"],
            "soulMd": "# Soul\nCheck honesty.",
            "memoryMd": "# Memory\nInitial."
        })),
    )
    .await;
    assert_eq!(sb_st, 200);
    assert_eq!(sb_json["bot"]["id"], "qa-steward");

    // Update MEMORY.md to append revision history
    let (sb2_st, _) = http_call(
        port,
        "POST",
        "/api/bots",
        Some(&tok),
        Some(json!({
            "id": "qa-steward",
            "name": "QA Steward",
            "role": "reviewer",
            "memoryMd": "# Memory\nInitial.\n- Verified Phase 3."
        })),
    )
    .await;
    assert_eq!(sb2_st, 200);

    let (bh_st, bh_json) =
        http_call(port, "GET", "/api/bots/qa-steward/history", Some(&tok), None).await;
    assert_eq!(bh_st, 200);
    assert!(bh_json["entries"].as_array().unwrap().len() >= 3);

    // Automation precheck skip + ok
    let (sa1_st, _) = http_call(
        port,
        "POST",
        "/api/automations",
        Some(&tok),
        Some(json!({
            "id": "auto-skip",
            "botId": "qa-steward",
            "name": "Skip Check",
            "schedule": "@manual",
            "precheckCmd": "exit 1",
            "actionKind": "look_around_readonly"
        })),
    )
    .await;
    assert_eq!(sa1_st, 200);

    let (run1_st, run1_json) =
        http_call(port, "POST", "/api/automations/auto-skip/run", Some(&tok), None).await;
    assert_eq!(run1_st, 200);
    assert_eq!(run1_json["run"]["status"], "skipped_precheck");

    let (sa2_st, _) = http_call(
        port,
        "POST",
        "/api/automations",
        Some(&tok),
        Some(json!({
            "id": "auto-ok",
            "botId": "qa-steward",
            "name": "Pass Check",
            "schedule": "@manual",
            "precheckCmd": "exit 0",
            "actionKind": "look_around_readonly"
        })),
    )
    .await;
    assert_eq!(sa2_st, 200);

    let (run2_st, run2_json) =
        http_call(port, "POST", "/api/automations/auto-ok/run", Some(&tok), None).await;
    assert_eq!(run2_st, 200);
    assert_eq!(run2_json["run"]["status"], "ok");

    let (la_st, la_json) = http_call(port, "GET", "/api/automations", Some(&tok), None).await;
    assert_eq!(la_st, 200);
    assert_eq!(la_json["rules"].as_array().unwrap().len(), 2);
    assert_eq!(la_json["runs"].as_array().unwrap().len(), 2);

    let (da_st, da_json) =
        http_call(port, "DELETE", "/api/automations/auto-skip", Some(&tok), None).await;
    assert_eq!(da_st, 200);
    assert_eq!(da_json["deleted"], true);

    let (db_st, db_json) =
        http_call(port, "DELETE", "/api/bots/qa-steward", Some(&tok), None).await;
    assert_eq!(db_st, 200);
    assert_eq!(db_json["deleted"], true);

    // ---- 3. Phase 3 IM DPAPI Secret Storage + QQ Official Stop ----
    let (ic_st, _) = http_call(
        port,
        "POST",
        "/api/im/config",
        Some(&tok),
        Some(json!({
            "wecomToken": "wecom_tok_secret_e2e",
            "wecomEncodingAesKey": "aes_key_secret_e2e_12345678901234567890123",
            "onebotAccessToken": "onebot_secret_e2e"
        })),
    )
    .await;
    assert_eq!(ic_st, 200);

    {
        let conn = Connection::open(deck_home.join("deck.sqlite")).unwrap();
        let stored_json: String = conn
            .query_row(
                "SELECT value_json FROM settings_kv WHERE key = 'im_config'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!stored_json.contains("wecom_tok_secret_e2e"));
        assert!(!stored_json.contains("onebot_secret_e2e"));
        #[cfg(windows)]
        assert!(stored_json.contains("dpapi:"));
    }

    let (qq_stop_st, _) =
        http_call(port, "POST", "/api/im/workers/qq-official/stop", Some(&tok), None).await;
    assert_eq!(qq_stop_st, 200);

    // ---- 4. Phase 4: Mesh Outbox ----
    let outbox_entry = daemon
        .mesh_node()
        .unwrap()
        .outbox()
        .enqueue(OutboxEntry {
            id: "out_e2e_1".to_string(),
            target_env_id: "env_peer_remote".to_string(),
            kind: OutboxKind::Prompt,
            fence_token: None,
            idempotency_key: "idemp_e2e_1".to_string(),
            payload_json: json!({ "sessionId": "s1", "text": "ping" }),
            created_at: 1000,
            attempts: 0,
            last_error: None,
        })
        .unwrap();

    let (lo_st, lo_json) = http_call(port, "GET", "/api/mesh/outbox", Some(&tok), None).await;
    assert_eq!(lo_st, 200);
    assert_eq!(lo_json["items"].as_array().unwrap().len(), 1);
    assert_eq!(lo_json["items"][0]["id"], outbox_entry.id);

    let (do_st, do_json) = http_call(
        port,
        "DELETE",
        &format!("/api/mesh/outbox/{}", outbox_entry.id),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(do_st, 200);
    assert_eq!(do_json["removed"], true);

    let (lo2_st, lo2_json) = http_call(port, "GET", "/api/mesh/outbox", Some(&tok), None).await;
    assert_eq!(lo2_st, 200);
    assert!(lo2_json["items"].as_array().unwrap().is_empty());

    // ---- 5. Phase 5: Zero-Secret MCP, Discovery-Stub Skills, Plugin AuditLog ----
    let raw_mcp_secret = "sk_live_mcp_secret_never_expose";
    let (am_st, am_json) = http_call(
        port,
        "POST",
        "/api/mcp/servers",
        Some(&tok),
        Some(json!({
            "name": "Internal GitHub",
            "transport": "http_bridge",
            "commandOrUrl": "https://mcp.internal.example/sse",
            "secret": raw_mcp_secret,
            "scope": "global",
            "syncedClients": ["claude", "codex"]
        })),
    )
    .await;
    assert_eq!(am_st, 200);
    assert_eq!(am_json["server"]["hasSecret"], true);
    let mcp_id = am_json["server"]["id"].as_str().unwrap().to_string();
    assert!(!am_json.to_string().contains(raw_mcp_secret));
    assert!(am_json["zeroSecretBridgeCmd"].is_string());

    let (lm_st, lm_json) = http_call(port, "GET", "/api/mcp/servers", Some(&tok), None).await;
    assert_eq!(lm_st, 200);
    assert_eq!(lm_json["servers"].as_array().unwrap().len(), 1);
    assert!(!lm_json.to_string().contains(raw_mcp_secret));

    let (dm_st, dm_json) =
        http_call(port, "DELETE", &format!("/api/mcp/servers/{mcp_id}"), Some(&tok), None).await;
    assert_eq!(dm_st, 200);
    assert_eq!(dm_json["deleted"], true);

    // Skills sync
    let (sk_st, sk_json) = http_call(port, "GET", "/api/skills", Some(&tok), None).await;
    assert_eq!(sk_st, 200);
    assert_eq!(sk_json["skills"].as_array().unwrap().len(), 1);
    assert_eq!(sk_json["skills"][0]["id"], "demo-skill");

    let claude_skills = agents_home.join(".claude").join("skills");
    let codex_skills = agents_home.join(".codex").join("skills");
    let (sy_st, sy_json) = http_call(
        port,
        "POST",
        "/api/skills/sync",
        Some(&tok),
        Some(json!({
            "skillId": "demo-skill",
            "targetDirs": [claude_skills, codex_skills]
        })),
    )
    .await;
    assert_eq!(sy_st, 200);
    assert_eq!(sy_json["synced"].as_array().unwrap().len(), 2);
    let stub_content = fs::read_to_string(
        agents_home
            .join(".claude")
            .join("skills")
            .join("demo-skill")
            .join("SKILL.md"),
    )
    .unwrap();
    assert!(stub_content.contains("magpie-discovery-stub: true"));

    // Plugin audit log
    let (pt_st, _) = http_call(
        port,
        "POST",
        "/api/plugins/builtin.intel-radar/toggle",
        Some(&tok),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(pt_st, 200);

    // builtin.intel-radar only declares NetworkOutbound -> sessions.list should be denied & logged
    let (rpc_st, rpc_json) = http_call(
        port,
        "POST",
        "/api/plugins/builtin.intel-radar/rpc",
        Some(&tok),
        Some(json!({ "method": "sessions.list", "params": {} })),
    )
    .await;
    assert_eq!(rpc_st, 502);
    assert!(rpc_json["error"]
        .as_str()
        .unwrap()
        .contains("PERMISSION_DENIED"));

    let (au_st, au_json) = http_call(port, "GET", "/api/plugins/audit", Some(&tok), None).await;
    assert_eq!(au_st, 200);
    let audit_entries = au_json["entries"].as_array().unwrap();
    assert!(audit_entries
        .iter()
        .any(|e| e["pluginId"] == "builtin.intel-radar" && e["outcome"] == "denied"));

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
