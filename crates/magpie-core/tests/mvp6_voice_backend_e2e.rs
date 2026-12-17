use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("magpie-mvp6b-{label}-{nanos}"));
    fs::create_dir_all(&p).unwrap();
    p
}

/// Builds a valid minimal 16kHz mono 16-bit PCM WAV header + silent/tone samples.
fn build_minimal_16k_wav(num_samples: usize) -> Vec<u8> {
    let data_len = (num_samples * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&16_000u32.to_le_bytes()); // 16kHz
    out.extend_from_slice(&32_000u32.to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits/sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..num_samples {
        let sample = ((i % 32) as i16) * 200;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

async fn http_call_raw(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    if !body.is_empty() {
        req.push_str(&format!(
            "Content-Type: {}\r\n",
            content_type.unwrap_or("application/json")
        ));
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");

    stream.write_all(req.as_bytes()).await.unwrap();
    if !body.is_empty() {
        stream.write_all(body).await.unwrap();
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();

    let sep = b"\r\n\r\n";
    let split_idx = raw
        .windows(sep.len())
        .position(|w| w == sep)
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split_idx]).to_string();
    let body_bytes = if split_idx + 4 <= raw.len() {
        raw[split_idx + 4..].to_vec()
    } else {
        Vec::new()
    };
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, head, body_bytes)
}

async fn http_json(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
    let (st, _, raw) = http_call_raw(port, method, path, token, Some("application/json"), &payload).await;
    let val = serde_json::from_slice::<Value>(&raw).unwrap_or(Value::Null);
    (st, val)
}

#[derive(Clone, Default)]
struct MockAudioState {
    stt_auth_seen: Arc<Mutex<Option<String>>>,
    stt_body_len: Arc<Mutex<usize>>,
    tts_requests: Arc<Mutex<Vec<Value>>>,
}

async fn mock_openai_transcriptions(
    State(st): State<MockAudioState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    *st.stt_auth_seen.lock().unwrap() = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    *st.stt_body_len.lock().unwrap() = body.len();
    let text_view = String::from_utf8_lossy(&body);
    assert!(text_view.contains("RIFF"), "expected WAV RIFF bytes in multipart body");
    Json(json!({ "text": "来自 OpenAI 兼容端点识别的中文语音指令" }))
}

async fn mock_openai_speech(
    State(st): State<MockAudioState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let auth = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != "Bearer sk-tts-secret-456" {
        return (StatusCode::UNAUTHORIZED, "bad auth").into_response();
    }
    st.tts_requests.lock().unwrap().push(body);
    let wav = build_minimal_16k_wav(160);
    ([(CONTENT_TYPE, "audio/wav")], wav).into_response()
}

async fn spawn_mock_openai_audio_server() -> (u16, MockAudioState, tokio::task::JoinHandle<()>) {
    let state = MockAudioState::default();
    let app = Router::new()
        .route("/v1/audio/transcriptions", post(mock_openai_transcriptions))
        .route("/v1/audio/speech", post(mock_openai_speech))
        .with_state(state.clone());
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (port, state, handle)
}

fn create_mock_whisper_cli(dir: &PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let script = dir.join("mock-whisper-cli.cmd");
        // Parse -of <prefix> and write <prefix>.json in standard whisper.cpp schema
        let content = r#"@echo off
setlocal enabledelayedexpansion
set OUTPREFIX=
:loop
if "%~1"=="" goto done
if "%~1"=="-of" (
  set OUTPREFIX=%~2
  shift
)
shift
goto loop
:done
if not "%OUTPREFIX%"=="" (
  > "%OUTPREFIX%.json" echo {"transcription":[{"text":"Offline Whisper RTX transcript"}]}
)
echo Offline Whisper RTX transcript
exit /b 0
"#;
        fs::write(&script, content).unwrap();
        script
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("mock-whisper-cli.sh");
        let content = r#"#!/bin/sh
OUTPREFIX=""
while [ $# -gt 0 ]; do
  if [ "$1" = "-of" ]; then
    OUTPREFIX="$2"
    shift 2
  else
    shift 1
  fi
done
if [ -n "$OUTPREFIX" ]; then
  printf '{"transcription":[{"text":"Offline Whisper RTX transcript"}]}' > "${OUTPREFIX}.json"
fi
echo "Offline Whisper RTX transcript"
"#;
        fs::write(&script, content).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();
        script
    }
}

fn create_mock_piper_cli(dir: &PathBuf, fixture_wav: &PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let script = dir.join("mock-piper-cli.cmd");
        let content = format!(
            r#"@echo off
setlocal enabledelayedexpansion
set OUTWAV=
:loop
if "%~1"=="" goto done
if "%~1"=="--output_file" (
  set OUTWAV=%~2
  shift
)
shift
goto loop
:done
copy /y "{}" "%OUTWAV%" >nul
exit /b 0
"#,
            fixture_wav.display()
        );
        fs::write(&script, content).unwrap();
        script
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("mock-piper-cli.sh");
        let content = format!(
            r#"#!/bin/sh
OUTWAV=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--output_file" ]; then
    OUTWAV="$2"
    shift 2
  else
    shift 1
  fi
done
cp "{}" "$OUTWAV"
"#,
            fixture_wav.display()
        );
        fs::write(&script, content).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();
        script
    }
}

#[tokio::test]
async fn mvp6b_offline_whisper_cli_openai_stt_tts_piper_and_secret_isolation_e2e() {
    let root = tmp_dir("voice");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    let bin_dir = root.join("bin");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();

    let whisper_model = bin_dir.join("ggml-small.bin");
    let piper_model = bin_dir.join("zh_CN-huayan-medium.onnx");
    let fixture_wav = bin_dir.join("fixture.wav");
    fs::write(&whisper_model, b"GGML_FAKE_MODEL").unwrap();
    fs::write(&piper_model, b"ONNX_FAKE_MODEL").unwrap();
    let sample_wav = build_minimal_16k_wav(320);
    fs::write(&fixture_wav, &sample_wav).unwrap();

    let mock_whisper = create_mock_whisper_cli(&bin_dir);
    let mock_piper = create_mock_piper_cli(&bin_dir, &fixture_wav);

    let (audio_port, audio_state, audio_handle) = spawn_mock_openai_audio_server().await;

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_mvp6b_01".to_string(),
        host_name: "MVP6B-PC".to_string(),
    })
    .await
    .expect("start daemon");

    // 1. Default capabilities honestly report local whisper/piper unconfigured
    let (cap_st, cap_json) = http_json(
        daemon.port,
        "GET",
        "/api/voice/capabilities",
        Some(&daemon.token),
        None,
    )
    .await;
    assert_eq!(cap_st, 200);
    assert_eq!(cap_json["capabilities"]["whisperReady"], false);
    assert_eq!(cap_json["capabilities"]["piperReady"], false);
    assert_eq!(cap_json["config"]["sttProvider"], "browser");

    // 2. Missing whisper model returns honest 400 error
    let (cfg_bad_st, _) = http_json(
        daemon.port,
        "POST",
        "/api/voice/config",
        Some(&daemon.token),
        Some(json!({
            "sttProvider": "whisper-cli",
            "whisperBinPath": mock_whisper.to_string_lossy(),
            "whisperModelPath": root.join("nonexistent-model.bin").to_string_lossy()
        })),
    )
    .await;
    assert_eq!(cfg_bad_st, 200);

    let (miss_st, miss_json) = http_json(
        daemon.port,
        "POST",
        "/api/voice/stt",
        Some(&daemon.token),
        Some(json!({ "audioBase64": STANDARD.encode(&sample_wav) })),
    )
    .await;
    assert_eq!(miss_st, 400);
    assert!(miss_json["error"]
        .as_str()
        .unwrap()
        .contains("WHISPER_MODEL_MISSING"));

    // 3. Configure real offline whisper-cli + piper-cli + encrypted API keys -> zero plaintext leak
    let stt_secret = "sk-stt-secret-123";
    let tts_secret = "sk-tts-secret-456";
    let (cfg_ok_st, cfg_ok_json) = http_json(
        daemon.port,
        "POST",
        "/api/voice/config",
        Some(&daemon.token),
        Some(json!({
            "sttProvider": "whisper-cli",
            "whisperBinPath": mock_whisper.to_string_lossy(),
            "whisperModelPath": whisper_model.to_string_lossy(),
            "whisperLanguage": "zh",
            "whisperUseGpu": true,
            "sttBaseUrl": format!("http://127.0.0.1:{audio_port}/v1"),
            "sttModel": "whisper-1",
            "sttApiKey": stt_secret,
            "ttsProvider": "piper-cli",
            "ttsBaseUrl": format!("http://127.0.0.1:{audio_port}/v1"),
            "ttsModel": "tts-1",
            "ttsVoice": "nova",
            "ttsSpeed": 1.15,
            "ttsApiKey": tts_secret,
            "piperBinPath": mock_piper.to_string_lossy(),
            "piperModelPath": piper_model.to_string_lossy(),
            "vadSilenceMs": 850,
            "vadThreshold": 0.02
        })),
    )
    .await;
    assert_eq!(cfg_ok_st, 200);
    assert_eq!(cfg_ok_json["capabilities"]["whisperReady"], true);
    assert_eq!(cfg_ok_json["capabilities"]["piperReady"], true);
    assert_eq!(cfg_ok_json["config"]["sttApiKeyConfigured"], true);
    assert_eq!(cfg_ok_json["config"]["ttsApiKeyConfigured"], true);
    let serialized = cfg_ok_json.to_string();
    assert!(!serialized.contains(stt_secret), "STT secret leaked in response!");
    assert!(!serialized.contains(tts_secret), "TTS secret leaked in response!");

    // 4. Offline whisper-cli STT with raw binary audio/wav upload
    let (w_st, _, w_raw) = http_call_raw(
        daemon.port,
        "POST",
        "/api/voice/stt?language=zh",
        Some(&daemon.token),
        Some("audio/wav"),
        &sample_wav,
    )
    .await;
    assert_eq!(w_st, 200, "whisper-cli STT failed: {}", String::from_utf8_lossy(&w_raw));
    let w_json: Value = serde_json::from_slice(&w_raw).unwrap();
    assert_eq!(w_json["ok"], true);
    assert_eq!(w_json["provider"], "whisper-cli");
    assert_eq!(w_json["text"], "Offline Whisper RTX transcript");

    // 5. Offline piper-cli TTS returns real WAV audio stream + provider header
    let tts_req = json!({ "text": "离线语音测试成功" }).to_string().into_bytes();
    let (p_st, p_head, p_bytes) = http_call_raw(
        daemon.port,
        "POST",
        "/api/voice/tts",
        Some(&daemon.token),
        Some("application/json"),
        &tts_req,
    )
    .await;
    assert_eq!(p_st, 200, "piper TTS failed: {}", String::from_utf8_lossy(&p_bytes));
    assert!(p_head.to_ascii_lowercase().contains("x-maple-tts-provider: piper-cli"));
    assert!(p_bytes.starts_with(b"RIFF"));

    // 6. Switch both STT and TTS to openai-compatible (secrets preserved without re-sending!)
    let (sw_st, sw_json) = http_json(
        daemon.port,
        "POST",
        "/api/voice/config",
        Some(&daemon.token),
        Some(json!({
            "sttProvider": "openai-compatible",
            "ttsProvider": "openai-compatible"
        })),
    )
    .await;
    assert_eq!(sw_st, 200);
    assert_eq!(sw_json["config"]["sttApiKeyConfigured"], true);
    assert_eq!(sw_json["config"]["ttsApiKeyConfigured"], true);

    let (oa_stt_st, _, oa_stt_raw) = http_call_raw(
        daemon.port,
        "POST",
        "/api/voice/stt",
        Some(&daemon.token),
        Some("audio/wav"),
        &sample_wav,
    )
    .await;
    assert_eq!(oa_stt_st, 200);
    let oa_stt_json: Value = serde_json::from_slice(&oa_stt_raw).unwrap();
    assert_eq!(oa_stt_json["provider"], "openai-compatible");
    assert!(oa_stt_json["text"].as_str().unwrap().contains("OpenAI 兼容端点"));
    assert_eq!(
        audio_state.stt_auth_seen.lock().unwrap().as_deref(),
        Some("Bearer sk-stt-secret-123")
    );
    assert!(*audio_state.stt_body_len.lock().unwrap() > sample_wav.len());

    let (oa_tts_st, oa_tts_head, oa_tts_bytes) = http_call_raw(
        daemon.port,
        "POST",
        "/api/voice/tts",
        Some(&daemon.token),
        Some("application/json"),
        &tts_req,
    )
    .await;
    assert_eq!(oa_tts_st, 200);
    assert!(oa_tts_head
        .to_ascii_lowercase()
        .contains("x-maple-tts-provider: openai-compatible"));
    assert!(oa_tts_bytes.starts_with(b"RIFF"));
    assert_eq!(audio_state.tts_requests.lock().unwrap().len(), 1);
    assert_eq!(audio_state.tts_requests.lock().unwrap()[0]["voice"], "nova");

    audio_handle.abort();
    daemon.shutdown().await;
    let _ = fs::remove_dir_all(&root);
}
