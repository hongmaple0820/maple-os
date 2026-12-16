use std::fs;
use std::path::PathBuf;

use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "magpie-c4-{tag}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&p).unwrap();
    p
}

async fn http_json(
    port: u16,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}{path}");
    let mut req = match method {
        "POST" => client.post(&url),
        "DELETE" => client.delete(&url),
        _ => client.get(&url),
    }
    .header("Authorization", format!("Bearer {token}"));
    if let Some(b) = body {
        req = req.header("Content-Type", "application/json").body(b.to_string());
    }
    let resp = req.send().await.expect("http send");
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let val = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    (status, val)
}

#[tokio::test]
async fn campaign4_usage_series_telemetry_currency_and_auto_theme_e2e() {
    let root = tmp_dir("telemetry");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let conf_dir = agents_home.join(".config").join("magpie");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&conf_dir).unwrap();

    // Seed real usage.jsonl with one unpriced custom model entry inside current hour
    let now_iso = chrono::Utc::now().to_rfc3339();
    fs::write(
        conf_dir.join("usage.jsonl"),
        format!(
            "{{\"t\":\"{now_iso}\",\"provider\":\"local-llm\",\"model\":\"mystery-unpriced-9b\",\"in\":1200,\"out\":400,\"cache_read\":100,\"ms\":350,\"ttft\":90}}\n"
        ),
    )
    .unwrap();

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c4_test".to_string(),
        host_name: "C4-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();

    // 1. Verify /api/tokens/series returns 24 buckets with real ingested telemetry & honest null cost
    let (st_ser, ser_json) = http_json(port, "GET", "/api/tokens/series?period=24h", &tok, None).await;
    assert_eq!(st_ser, 200);
    let buckets = ser_json["buckets"].as_array().unwrap();
    assert_eq!(buckets.len(), 24);
    let total_reqs: u64 = buckets.iter().map(|b| b["requests"].as_u64().unwrap_or(0)).sum();
    let total_toks: u64 = buckets.iter().map(|b| b["totalTokens"].as_u64().unwrap_or(0)).sum();
    assert!(total_reqs >= 1, "expected ingested request in series: {ser_json}");
    assert!(total_toks >= 1700, "expected >=1700 tokens in series: {ser_json}");
    assert!(
        buckets.iter().all(|b| b["costUsd"].is_null()),
        "unpriced model must stay null costUsd (honesty invariant): {ser_json}"
    );

    // 2. Verify /api/tokens/series?period=7d returns 7 buckets
    let (st_7d, ser_7d) = http_json(port, "GET", "/api/tokens/series?period=7d", &tok, None).await;
    assert_eq!(st_7d, 200);
    assert_eq!(ser_7d["buckets"].as_array().unwrap().len(), 7);

    // 3. Verify auto theme + CNY currency + receiptTheme persistence
    let (st_set, saved) = http_json(
        port,
        "POST",
        "/api/settings",
        &tok,
        Some(json!({
            "theme": "auto",
            "currency": "CNY",
            "cnyRate": 7.3,
            "receiptTheme": "cyber"
        })),
    )
    .await;
    assert_eq!(st_set, 200);
    assert_eq!(saved["theme"], "auto");
    assert_eq!(saved["currency"], "CNY");
    assert_eq!(saved["receiptTheme"], "cyber");

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
}
