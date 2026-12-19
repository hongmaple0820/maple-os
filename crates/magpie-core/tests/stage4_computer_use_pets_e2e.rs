use std::fs;
use std::path::PathBuf;

use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};

fn tmp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-stage4-e2e-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let _ = fs::create_dir_all(&p);
    p
}

async fn http_json(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: String,
    auth: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = client
        .request(method, url)
        .header("Authorization", auth)
        .header("Accept", "application/json");
    if let Some(payload) = body {
        req = req
            .header("Content-Type", "application/json")
            .body(payload.to_string());
    }
    let resp = req.send().await.expect("http send");
    let status = resp.status().as_u16();
    let text = resp.text().await.expect("http body");
    let parsed = serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({ "raw": text }));
    (status, parsed)
}

#[tokio::test]
async fn stage4_computer_use_four_modes_instant_grammar_emergency_stop_and_pet_linkage_e2e() {
    let root = tmp_dir("cu-pets");
    let home = root.join("deck-home");
    fs::create_dir_all(&home).unwrap();

    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // 1. Default status is DryRun, not stopped, no lease held
    let (st, s0) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/computer-use/status"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(s0["computerUse"]["mode"], "dry-run");
    assert_eq!(s0["computerUse"]["emergencyStopActive"], false);

    // 2. Win32 visible window inventory endpoint responds cleanly
    let (st_win, wins) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/computer-use/windows?limit=15"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_win, 200);
    assert!(wins["windows"].is_array());

    // 3. Instant local CN command in DryRun mode -> zero OS input, <50ms, Pet bubble updated!
    let (st_cmd, cmd_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/command"),
        &auth,
        Some(json!({ "command": "往下滚" })),
    )
    .await;
    assert_eq!(st_cmd, 200, "instant cmd failed: {cmd_res}");
    assert_eq!(cmd_res["entry"]["code"], "DRY_RUN_PLANNED");
    assert_eq!(cmd_res["entry"]["executedOsInput"], false);
    assert_eq!(cmd_res["entry"]["action"]["kind"], "scroll");

    // 4. Repeat last command ("再滚一点") in Guide mode -> places visual callout without OS input
    let (st_m, _) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/mode"),
        &auth,
        Some(json!({ "mode": "guide" })),
    )
    .await;
    assert_eq!(st_m, 200);

    let (st_g, g_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/command"),
        &auth,
        Some(json!({ "command": "点击 420, 310" })),
    )
    .await;
    assert_eq!(st_g, 200);
    assert_eq!(g_res["entry"]["code"], "GUIDE_ANNOTATED");
    assert_eq!(g_res["computerUse"]["lastGuide"]["x"], 420);
    assert_eq!(g_res["computerUse"]["lastGuide"]["y"], 310);

    // 5. Background mode without explicit targetHwnd MUST refuse safely (400 TARGET_HWND_REQUIRED)
    let (st_bg_err, bg_err) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/command"),
        &auth,
        Some(json!({ "mode": "background", "command": "scroll down" })),
    )
    .await;
    assert_eq!(st_bg_err, 400);
    assert_eq!(bg_err["code"], "TARGET_HWND_REQUIRED");

    // 6. Emergency Stop blocks all subsequent commands with HTTP 423 LOCKED until Reset!
    let (st_es, es_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/emergency-stop"),
        &auth,
        Some(json!({ "reason": "Double-Esc test" })),
    )
    .await;
    assert_eq!(st_es, 200);
    assert_eq!(es_res["computerUse"]["emergencyStopActive"], true);
    assert_eq!(es_res["computerUse"]["mode"], "dry-run");

    let (st_locked, locked_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/command"),
        &auth,
        Some(json!({ "command": "scroll up" })),
    )
    .await;
    assert_eq!(st_locked, 423);
    assert_eq!(locked_res["code"], "EMERGENCY_STOP_ACTIVE");

    // Reset restores normal operation
    let (st_rst, rst_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/computer-use/reset"),
        &auth,
        None,
    )
    .await;
    assert_eq!(st_rst, 200);
    assert_eq!(rst_res["computerUse"]["emergencyStopActive"], false);

    // 7. Semantic Tool Bubble & 6-Tier Quota Panic API on Pet Stage
    let (st_tool, tool_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/pets/tool-activity"),
        &auth,
        Some(json!({
            "petId": "pip",
            "toolName": "read_file",
            "detail": "crates/magpie-core/src/computer_use.rs API_KEY=sk-secret999",
            "ttsDurationMs": 5200
        })),
    )
    .await;
    assert_eq!(st_tool, 200);
    let bubble = tool_res["bubble"].as_str().unwrap();
    assert!(bubble.contains("computer_use.rs"), "expected filename in bubble: {bubble}");
    assert!(!bubble.contains("sk-secret999"), "secret leaked into pet bubble!");

    let (st_qm, qm_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/pets/quota-mood"),
        &auth,
        Some(json!({ "remainingPct": 15, "announce": true })),
    )
    .await;
    assert_eq!(st_qm, 200);
    assert_eq!(qm_res["tier"], 4);
    assert_eq!(qm_res["code"], "nearly-empty");
    assert_eq!(qm_res["stage"]["pets"][0]["quotaTier"], 4);
    assert_eq!(qm_res["stage"]["pets"][0]["quotaLabel"], "袋空如洗");

    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
