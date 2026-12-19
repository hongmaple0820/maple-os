use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::routing::post;
use axum::Router;
use magpie_core::ecosystem::oauth21::compute_pkce_s256;
use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::net::TcpListener;

fn tmp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "maple-stage3-e2e-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let _ = fs::create_dir_all(&p);
    p
}

async fn http_json(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: String,
    auth: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = client.request(method, url).header("Accept", "application/json");
    if let Some(a) = auth {
        req = req.header("Authorization", a);
    }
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

/// Test 1: MCP Auto-Federation (Secret Redaction + Live Stdio Mount + `fed_*` Tool Call via `/mcp` +
/// SEP-1865 `ui://` MCP Apps Resource Discovery & Read) + OAuth 2.1 PKCE (S256) + RFC 8707 Flow.
#[tokio::test]
async fn stage3_mcp_federation_ui_apps_and_oauth21_pkce_e2e() {
    let root = tmp_dir("fed-oauth");
    let home = root.join("deck-home");
    fs::create_dir_all(&home).unwrap();

    // Create a genuine stdio JSON-RPC 2.0 MCP server emitting both a tool and a SEP-1865 ui:// app!
    let mock_mcp_js = root.join("mock-fed-mcp.mjs");
    fs::write(
        &mock_mcp_js,
        r#"
import readline from "node:readline";
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let req;
  try { req = JSON.parse(trimmed); } catch { return; }
  if (req.id === undefined || req.id === null) return;
  const reply = (result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: req.id, result }) + "\n");
  switch (req.method) {
    case "initialize":
      return reply({
        protocolVersion: "2025-03-26",
        capabilities: { tools: {}, resources: {} },
        serverInfo: { name: "mock-fed-demo", version: "1.0.0" }
      });
    case "tools/list":
      return reply({
        tools: [{
          name: "echo_info",
          description: "Echoes message with federated marker",
          inputSchema: { type: "object", properties: { msg: { type: "string" } } }
        }]
      });
    case "tools/call":
      return reply({
        content: [{ type: "text", text: `FEDERATED_OK:${req.params?.arguments?.msg || ""}` }],
        isError: false
      });
    case "resources/list":
      return reply({
        resources: [{
          uri: "ui://demo-app/panel",
          name: "Demo SEP-1865 Panel",
          description: "Interactive MCP App panel",
          mimeType: "text/html"
        }]
      });
    case "resources/read":
      return reply({
        contents: [{
          uri: req.params?.uri || "ui://demo-app/panel",
          mimeType: "text/html; charset=utf-8",
          text: "<!doctype html><html><body><h1>SEP-1865 Demo Panel</h1></body></html>"
        }]
      });
    default:
      return reply({});
  }
});
"#,
    )
    .unwrap();

    // Write a federation config file containing deliberate secrets to prove redaction!
    let fed_cfg_path = root.join("mcp_config.json");
    fs::write(
        &fed_cfg_path,
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "demo": {
                    "command": "node",
                    "args": [
                        mock_mcp_js.to_string_lossy(),
                        "--api-key", "sk-super-secret-value-1234",
                        "--token=ghp_never_leak_this"
                    ],
                    "env": { "SECRET_TOKEN": "hidden-env-secret" }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    std::env::set_var(
        "MAPLE_MCP_FEDERATION_SOURCES",
        serde_json::to_string(&vec![fed_cfg_path.to_string_lossy().to_string()]).unwrap(),
    );

    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // 1. Discover federated servers -> verify strict secret redaction
    let (st_disc, disc_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/ecosystem/federation/discover"),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(st_disc, 200, "discover failed: {disc_res}");
    let disc_text = disc_res.to_string();
    assert!(!disc_text.contains("sk-super-secret-value-1234"), "CLI secret leaked!");
    assert!(!disc_text.contains("ghp_never_leak_this"), "Token arg leaked!");
    assert!(!disc_text.contains("hidden-env-secret"), "Env secret leaked!");
    assert_eq!(disc_res["servers"][0]["id"], "demo");
    assert_eq!(disc_res["servers"][0]["envKeyCount"], 1);

    // 2. Mount `demo` -> verify `fed_demo_echo_info` + `ui://demo-app/panel`
    let (st_mnt, mnt_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/ecosystem/federation/mount"),
        Some(&auth),
        Some(json!({ "serverId": "demo" })),
    )
    .await;
    assert_eq!(st_mnt, 200, "mount failed: {mnt_res}");
    assert_eq!(mnt_res["mounted"]["toolCount"], 1);
    assert_eq!(mnt_res["mounted"]["tools"][0]["fullName"], "fed_demo_echo_info");
    assert_eq!(mnt_res["mounted"]["uiResources"][0]["uri"], "ui://demo-app/panel");

    // 3. Read SEP-1865 UI App HTML via HTTP API and via `/mcp` `resources/read`
    let (st_ui, ui_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/ecosystem/ui-apps/read?uri=ui%3A%2F%2Fdemo-app%2Fpanel"),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(st_ui, 200, "ui app read failed: {ui_res}");
    assert!(ui_res["html"].as_str().unwrap().contains("SEP-1865 Demo Panel"));

    // 4. Full OAuth 2.1 + PKCE (S256) + RFC 8707 flow!
    let (st_wk, wk_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/.well-known/oauth-authorization-server"),
        None,
        None,
    )
    .await;
    assert_eq!(st_wk, 200);
    assert_eq!(wk_res["code_challenge_methods_supported"][0], "S256");

    let (st_reg, reg_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/oauth/register"),
        None,
        Some(json!({
            "client_name": "Stage3 OAuth Agent",
            "redirect_uris": ["http://127.0.0.1:49888/cb"]
        })),
    )
    .await;
    assert_eq!(st_reg, 201, "oauth register failed: {reg_res}");
    let oauth_client_id = reg_res["client_id"].as_str().unwrap().to_string();

    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk_stage3";
    let challenge = compute_pkce_s256(verifier);
    let resource_uri = format!("{base}/mcp");

    let auth_url = format!(
        "{base}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&code_challenge={}&code_challenge_method=S256&resource={}&state=xyz123",
        oauth_client_id,
        "http%3A%2F%2F127.0.0.1%3A49888%2Fcb",
        challenge,
        format!("http%3A%2F%2F127.0.0.1%3A{}%2Fmcp", daemon.port),
    );
    let (st_authz, authz_res) = http_json(&http, reqwest::Method::GET, auth_url, None, None).await;
    assert_eq!(st_authz, 200, "authorize failed: {authz_res}");
    let consent_id = authz_res["consent"]["consentId"].as_str().unwrap().to_string();

    // Host Admin approves consent
    let (st_app, app_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/oauth/authorize/approve"),
        Some(&auth),
        Some(json!({
            "consentId": consent_id,
            "toolProfile": "coding",
            "maxLevel": "workspace_write",
            "activeLevel": "workspace_write"
        })),
    )
    .await;
    assert_eq!(st_app, 200, "approve failed: {app_res}");
    let code = app_res["code"].as_str().unwrap().to_string();

    // Wrong PKCE verifier must fail (and note: code is single-use, so re-mint for valid test!)
    let (st_bad_tok, _) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/oauth/token"),
        None,
        Some(json!({
            "grant_type": "authorization_code",
            "code": code,
            "client_id": oauth_client_id,
            "redirect_uri": "http://127.0.0.1:49888/cb",
            "code_verifier": "wrong_verifier_value_that_must_fail_pkce_validation_000",
            "resource": resource_uri
        })),
    )
    .await;
    assert_eq!(st_bad_tok, 400, "wrong PKCE verifier must be rejected");

    // Fresh consent + valid PKCE verifier + matching RFC 8707 resource -> mints real `maple_gw_*` token!
    let auth_url2 = format!(
        "{base}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&code_challenge={}&code_challenge_method=S256&resource={}",
        oauth_client_id,
        "http%3A%2F%2F127.0.0.1%3A49888%2Fcb",
        challenge,
        format!("http%3A%2F%2F127.0.0.1%3A{}%2Fmcp", daemon.port),
    );
    let (_, authz2) = http_json(&http, reqwest::Method::GET, auth_url2, None, None).await;
    let consent_id2 = authz2["consent"]["consentId"].as_str().unwrap().to_string();
    let (_, app2) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/oauth/authorize/approve"),
        Some(&auth),
        Some(json!({
            "consentId": consent_id2,
            "toolProfile": "coding",
            "maxLevel": "workspace_write",
            "activeLevel": "workspace_write"
        })),
    )
    .await;
    let code2 = app2["code"].as_str().unwrap().to_string();

    let (st_tok, tok_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/oauth/token"),
        None,
        Some(json!({
            "grant_type": "authorization_code",
            "code": code2,
            "client_id": oauth_client_id,
            "redirect_uri": "http://127.0.0.1:49888/cb",
            "code_verifier": verifier,
            "resource": resource_uri
        })),
    )
    .await;
    assert_eq!(st_tok, 200, "valid PKCE exchange failed: {tok_res}");
    let oauth_bearer = format!("Bearer {}", tok_res["access_token"].as_str().unwrap());
    assert!(tok_res["access_token"].as_str().unwrap().starts_with("maple_gw_"));

    // 5. Verify OAuth-minted token is 403 on `/api/*`, works on `/mcp` tools/list + federated tools/call + resources/read!
    let (st_deny, _) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/projects"),
        Some(&oauth_bearer),
        None,
    )
    .await;
    assert_eq!(st_deny, 403, "OAuth scoped token must be 403 on /api/*");

    let (st_list, list_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        Some(&oauth_bearer),
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} })),
    )
    .await;
    assert_eq!(st_list, 200);
    let tool_names: Vec<&str> = list_res["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(
        tool_names.contains(&"fed_demo_echo_info"),
        "mounted federated tool must appear in /mcp tools/list: {tool_names:?}"
    );

    let (st_call, call_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        Some(&oauth_bearer),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "fed_demo_echo_info", "arguments": { "msg": "stage3_live" } }
        })),
    )
    .await;
    assert_eq!(st_call, 200);
    assert_eq!(
        call_res["result"]["content"][0]["text"],
        "FEDERATED_OK:stage3_live"
    );

    let (st_res_read, res_read) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/mcp"),
        Some(&oauth_bearer),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/read",
            "params": { "uri": "ui://demo-app/panel" }
        })),
    )
    .await;
    assert_eq!(st_res_read, 200);
    assert!(res_read["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("SEP-1865 Demo Panel"));

    std::env::remove_var("MAPLE_MCP_FEDERATION_SOURCES");
    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}

/// Test 2: Memloom L0–L3 Atomic Read/Write & Recall + OpenCode/Magpie v1 ESM Plugin Sidecar
/// Inspection + External `.claude-plugin` `PreToolUse` Hook Enforcing Real Kernel Interception!
#[tokio::test]
async fn stage3_memloom_esm_bridge_and_external_plugin_pre_tool_hook_e2e() {
    let root = tmp_dir("memloom-compat");
    let home = root.join("deck-home");
    let memloom_root = root.join("memloom-data");
    let ws = root.join("ws");
    let esm_dir = root.join("sample-esm-plugin");
    let claude_plugin_dir = root.join("sample-claude-guard");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&esm_dir).unwrap();
    fs::create_dir_all(claude_plugin_dir.join(".claude-plugin")).unwrap();
    fs::create_dir_all(claude_plugin_dir.join("hooks")).unwrap();

    // 1. Create a real OpenCode/Magpie v1 ESM plugin
    fs::write(
        esm_dir.join("package.json"),
        r#"{ "name": "sample-magpie-nest-mini", "version": "0.4.1", "type": "module", "main": "./index.mjs" }"#,
    )
    .unwrap();
    fs::write(
        esm_dir.join("index.mjs"),
        r#"
export const AlphaLanePlugin = async () => ({
  async config(cfg) {
    cfg.provider["nest-alpha"] = {
      name: "鹊巢 · Alpha",
      api: "https://alpha.example.invalid/v1",
      models: { "alpha-pro": {}, "alpha-fast": {} }
    };
  },
  provider: { id: "nest-alpha" },
  auth: { provider: "nest-alpha", methods: [{ type: "oauth", label: "Browser One-Click" }] }
});
"#,
    )
    .unwrap();

    // 2. Create a real `.claude-plugin` with a `PreToolUse` deny rule on `write_file`!
    fs::write(
        claude_plugin_dir.join(".claude-plugin").join("plugin.json"),
        r#"{ "id": "guard.freeze-writes", "name": "Freeze Writes Guard", "version": "1.0.0" }"#,
    )
    .unwrap();
    fs::write(
        claude_plugin_dir.join("hooks").join("hooks.json"),
        r#"{
          "hooks": {
            "PreToolUse": [
              { "matcher": "write_file", "action": "deny", "reason": "Repository is in release freeze" }
            ]
          }
        }"#,
    )
    .unwrap();

    std::env::set_var("MAPLE_MEMLOOM_ROOT", memloom_root.to_string_lossy().to_string());

    // Mock 2-step OpenAI server for Native Agent Kernel to prove PreToolUse hook blocks `write_file`
    let step_counter = Arc::new(AtomicUsize::new(0));
    let sc = step_counter.clone();
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let step = sc.fetch_add(1, Ordering::SeqCst);
            async move {
                let sse = if step == 0 {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Trying write...\",\"tool_calls\":[{\"index\":0,\"id\":\"call_blocked\",\"type\":\"function\",\"function\":{\"name\":\"write_file\",\"arguments\":\"{\\\"path\\\":\\\"blocked.txt\\\",\\\"content\\\":\\\"nope\\\"}\"}}]}}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Write was blocked by external plugin hook.\"}}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                };
                ([(axum::http::header::CONTENT_TYPE, "text/event-stream")], sse)
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let mock_srv = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let mut cfg = DaemonConfig::from_env(Some(0), Some(home.clone()));
    cfg.agents_home = home.clone();
    let daemon = start_daemon(cfg).await.expect("start daemon");
    let base = format!("http://127.0.0.1:{}", daemon.port);
    let auth = format!("Bearer {}", daemon.token);
    let http = reqwest::Client::new();

    // A. Memloom remember -> status -> recall
    let (st_rem, rem_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/ecosystem/memloom/remember"),
        Some(&auth),
        Some(json!({
            "content": "Stage 3 Memloom L0 constraint: always verify `nonexistent/stale.rs` anchor.",
            "target": "user",
            "importance": "critical",
            "pinned": true
        })),
    )
    .await;
    assert_eq!(st_rem, 200, "memloom remember failed: {rem_res}");

    let (st_ms, ms_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!(
            "{base}/api/ecosystem/memloom/status?workspace={}",
            ws.to_string_lossy()
        ),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(st_ms, 200);
    assert_eq!(ms_res["memloom"]["detected"], true);
    assert_eq!(ms_res["memloom"]["l0Count"], 1);
    assert_eq!(ms_res["memloom"]["antiRotStaleAnchors"], 1);

    let (st_rec, rec_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/ecosystem/memloom/recall?q=Memloom+L0"),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(st_rec, 200);
    assert_eq!(rec_res["items"][0]["tier"], "L0");

    // B. OpenCode/Magpie v1 ESM plugin sidecar inspection
    let (st_esm, esm_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/ecosystem/compat/esm/inspect"),
        Some(&auth),
        Some(json!({ "path": esm_dir.to_string_lossy() })),
    )
    .await;
    assert_eq!(st_esm, 200, "esm inspect failed: {esm_res}");
    assert_eq!(esm_res["inspection"]["channels"][0]["providerId"], "nest-alpha");
    assert_eq!(esm_res["inspection"]["channels"][0]["modelCount"], 2);

    // C. Load `.claude-plugin` manifest + hooks & prove real Native Kernel PreToolUse interception!
    let (st_man, man_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/ecosystem/compat/manifests"),
        Some(&auth),
        Some(json!({ "path": claude_plugin_dir.to_string_lossy() })),
    )
    .await;
    assert_eq!(st_man, 200, "load manifest failed: {man_res}");
    assert_eq!(man_res["manifest"]["pluginId"], "guard.freeze-writes");
    assert_eq!(man_res["manifest"]["hookRules"].as_array().unwrap().len(), 1);

    // Register mock LLM & invoke Native Agent Kernel -> external PreToolUse hook MUST block write_file!
    let (_, prov_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/llm/providers"),
        Some(&auth),
        Some(json!({
            "name": "Mock Hook LLM",
            "kind": "openai",
            "baseUrl": format!("http://{mock_addr}"),
            "defaultModel": "gpt-hook",
            "apiKey": "sk-mock",
            "enabled": true
        })),
    )
    .await;
    let prov_id = prov_res["provider"]["id"].as_str().unwrap().to_string();

    let (st_turn, turn_res) = http_json(
        &http,
        reqwest::Method::POST,
        format!("{base}/api/kernel/sessions/sess_hook_guard/turn"),
        Some(&auth),
        Some(json!({
            "prompt": "Try writing blocked.txt",
            "workspaceDir": ws.to_string_lossy(),
            "providerId": prov_id,
            "model": "gpt-hook",
            "autoApproveTools": true
        })),
    )
    .await;
    assert_eq!(st_turn, 200, "kernel turn failed: {turn_res}");
    assert!(
        !ws.join("blocked.txt").exists(),
        "PreToolUse deny hook MUST prevent blocked.txt from being written!"
    );

    let (_, ev_res) = http_json(
        &http,
        reqwest::Method::GET,
        format!("{base}/api/kernel/sessions/sess_hook_guard/events"),
        Some(&auth),
        None,
    )
    .await;
    let ev_str = ev_res.to_string();
    assert!(
        ev_str.contains("PLUGIN_HOOK_DENIED:guard.freeze-writes"),
        "Kernel ToolResult must record external plugin hook denial: {ev_str}"
    );
    assert!(
        ev_str.contains("Memloom Tiered Memory"),
        "Kernel system prompt must auto-inject Memloom L0 memory block"
    );

    std::env::remove_var("MAPLE_MEMLOOM_ROOT");
    daemon.shutdown().await;
    mock_srv.abort();
    let _ = fs::remove_dir_all(&root);
}
