//! Local Offline Whisper STT (`whisper-cli`), OpenAI-Compatible STT/TTS, and Local Piper TTS Backend.
//!
//! Zero native C++/CUDA compile dependencies in `magpie-core`: invokes local binaries in isolated
//! child processes (supporting GPU flags such as RTX CUDA in `whisper.cpp`) or speaks standard
//! OpenAI `/v1/audio/{transcriptions,speech}` HTTP protocols over `reqwest`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use uuid::Uuid;

use crate::secrets::{protect_secret, unprotect_secret};
use crate::storage::Storage;

pub const VOICE_CONFIG_KV_KEY: &str = "voice_config";
pub const MAX_STT_AUDIO_BYTES: usize = 15 * 1024 * 1024; // 15 MiB
pub const MAX_TTS_TEXT_CHARS: usize = 4_000;

fn default_stt_provider() -> String {
    "browser".to_string()
}

fn default_tts_provider() -> String {
    "browser".to_string()
}

fn default_whisper_language() -> String {
    "zh".to_string()
}

fn default_true() -> bool {
    true
}

fn default_stt_model() -> String {
    "whisper-1".to_string()
}

fn default_tts_model() -> String {
    "tts-1".to_string()
}

fn default_tts_voice() -> String {
    "alloy".to_string()
}

fn default_tts_speed() -> f64 {
    1.0
}

fn default_vad_silence_ms() -> u32 {
    900
}

fn default_vad_threshold() -> f64 {
    0.018
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceConfig {
    #[serde(default = "default_stt_provider")]
    pub stt_provider: String,
    #[serde(default)]
    pub whisper_bin_path: String,
    #[serde(default)]
    pub whisper_model_path: String,
    #[serde(default = "default_whisper_language")]
    pub whisper_language: String,
    #[serde(default = "default_true")]
    pub whisper_use_gpu: bool,
    #[serde(default)]
    pub stt_base_url: String,
    #[serde(default = "default_stt_model")]
    pub stt_model: String,
    #[serde(default)]
    pub stt_api_key: String,

    #[serde(default = "default_tts_provider")]
    pub tts_provider: String,
    #[serde(default)]
    pub tts_base_url: String,
    #[serde(default = "default_tts_model")]
    pub tts_model: String,
    #[serde(default = "default_tts_voice")]
    pub tts_voice: String,
    #[serde(default = "default_tts_speed")]
    pub tts_speed: f64,
    #[serde(default)]
    pub tts_api_key: String,
    #[serde(default)]
    pub piper_bin_path: String,
    #[serde(default)]
    pub piper_model_path: String,

    #[serde(default = "default_vad_silence_ms")]
    pub vad_silence_ms: u32,
    #[serde(default = "default_vad_threshold")]
    pub vad_threshold: f64,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            stt_provider: default_stt_provider(),
            whisper_bin_path: String::new(),
            whisper_model_path: String::new(),
            whisper_language: default_whisper_language(),
            whisper_use_gpu: true,
            stt_base_url: String::new(),
            stt_model: default_stt_model(),
            stt_api_key: String::new(),
            tts_provider: default_tts_provider(),
            tts_base_url: String::new(),
            tts_model: default_tts_model(),
            tts_voice: default_tts_voice(),
            tts_speed: default_tts_speed(),
            tts_api_key: String::new(),
            piper_bin_path: String::new(),
            piper_model_path: String::new(),
            vad_silence_ms: default_vad_silence_ms(),
            vad_threshold: default_vad_threshold(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicePublicConfig {
    pub stt_provider: String,
    pub whisper_bin_path: String,
    pub whisper_model_path: String,
    pub whisper_language: String,
    pub whisper_use_gpu: bool,
    pub stt_base_url: String,
    pub stt_model: String,
    pub stt_api_key_configured: bool,

    pub tts_provider: String,
    pub tts_base_url: String,
    pub tts_model: String,
    pub tts_voice: String,
    pub tts_speed: f64,
    pub tts_api_key_configured: bool,
    pub piper_bin_path: String,
    pub piper_model_path: String,

    pub vad_silence_ms: u32,
    pub vad_threshold: f64,
}

impl From<&VoiceConfig> for VoicePublicConfig {
    fn from(c: &VoiceConfig) -> Self {
        Self {
            stt_provider: c.stt_provider.clone(),
            whisper_bin_path: c.whisper_bin_path.clone(),
            whisper_model_path: c.whisper_model_path.clone(),
            whisper_language: c.whisper_language.clone(),
            whisper_use_gpu: c.whisper_use_gpu,
            stt_base_url: c.stt_base_url.clone(),
            stt_model: c.stt_model.clone(),
            stt_api_key_configured: !c.stt_api_key.trim().is_empty(),
            tts_provider: c.tts_provider.clone(),
            tts_base_url: c.tts_base_url.clone(),
            tts_model: c.tts_model.clone(),
            tts_voice: c.tts_voice.clone(),
            tts_speed: c.tts_speed,
            tts_api_key_configured: !c.tts_api_key.trim().is_empty(),
            piper_bin_path: c.piper_bin_path.clone(),
            piper_model_path: c.piper_model_path.clone(),
            vad_silence_ms: c.vad_silence_ms,
            vad_threshold: c.vad_threshold,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCapabilitiesReport {
    pub stt_provider: String,
    pub tts_provider: String,
    pub whisper_cli_found: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whisper_cli_path: Option<String>,
    pub whisper_model_exists: bool,
    pub whisper_ready: bool,
    pub openai_stt_ready: bool,
    pub active_stt_ready: bool,

    pub piper_cli_found: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piper_cli_path: Option<String>,
    pub piper_model_exists: bool,
    pub piper_ready: bool,
    pub openai_tts_ready: bool,
    pub active_tts_ready: bool,

    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttOutcome {
    pub ok: bool,
    pub text: String,
    pub provider: String,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TtsAudioOutcome {
    pub audio_bytes: Vec<u8>,
    pub content_type: String,
    pub provider: String,
    pub duration_ms: u64,
}

pub fn normalize_stt_provider(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "whisper-cli" | "whisper" | "local-whisper" => "whisper-cli",
        "openai-compatible" | "openai" | "http" => "openai-compatible",
        _ => "browser",
    }
}

pub fn normalize_tts_provider(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "openai-compatible" | "openai" | "http" => "openai-compatible",
        "piper-cli" | "piper" | "local-piper" => "piper-cli",
        _ => "browser",
    }
}

pub fn load_voice_config(storage: &Storage) -> VoiceConfig {
    let Ok(Some(raw)) = storage.load_kv_json(VOICE_CONFIG_KV_KEY) else {
        return VoiceConfig::default();
    };
    let Ok(mut cfg) = serde_json::from_str::<VoiceConfig>(&raw) else {
        return VoiceConfig::default();
    };
    if let Ok(plain) = unprotect_secret(&cfg.stt_api_key) {
        cfg.stt_api_key = plain;
    }
    if let Ok(plain) = unprotect_secret(&cfg.tts_api_key) {
        cfg.tts_api_key = plain;
    }
    cfg.stt_provider = normalize_stt_provider(&cfg.stt_provider).to_string();
    cfg.tts_provider = normalize_tts_provider(&cfg.tts_provider).to_string();
    cfg.tts_speed = cfg.tts_speed.clamp(0.5, 2.0);
    cfg.vad_silence_ms = cfg.vad_silence_ms.clamp(300, 4_000);
    cfg.vad_threshold = cfg.vad_threshold.clamp(0.003, 0.25);
    cfg
}

pub fn save_voice_config(storage: &Storage, cfg: &VoiceConfig) -> Result<(), String> {
    let mut stored = cfg.clone();
    stored.stt_provider = normalize_stt_provider(&stored.stt_provider).to_string();
    stored.tts_provider = normalize_tts_provider(&stored.tts_provider).to_string();
    stored.tts_speed = stored.tts_speed.clamp(0.5, 2.0);
    stored.vad_silence_ms = stored.vad_silence_ms.clamp(300, 4_000);
    stored.vad_threshold = stored.vad_threshold.clamp(0.003, 0.25);
    stored.stt_api_key = protect_secret(&stored.stt_api_key);
    stored.tts_api_key = protect_secret(&stored.tts_api_key);
    let json_str = serde_json::to_string(&stored).map_err(|e| e.to_string())?;
    storage.save_kv_json(VOICE_CONFIG_KV_KEY, &json_str)
}

fn find_on_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn resolve_whisper_binary(configured: &str) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
        return find_on_path(&[trimmed]);
    }
    #[cfg(windows)]
    {
        find_on_path(&["whisper-cli.exe", "whisper-cli.cmd", "whisper-cpp.exe", "whisper.exe"])
    }
    #[cfg(not(windows))]
    {
        find_on_path(&["whisper-cli", "whisper-cpp", "whisper"])
    }
}

pub fn resolve_piper_binary(configured: &str) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
        return find_on_path(&[trimmed]);
    }
    #[cfg(windows)]
    {
        find_on_path(&["piper.exe", "piper.cmd", "piper.bat"])
    }
    #[cfg(not(windows))]
    {
        find_on_path(&["piper"])
    }
}

pub fn probe_voice_capabilities(cfg: &VoiceConfig) -> VoiceCapabilitiesReport {
    let whisper_bin = resolve_whisper_binary(&cfg.whisper_bin_path);
    let whisper_model_exists = !cfg.whisper_model_path.trim().is_empty()
        && Path::new(cfg.whisper_model_path.trim()).is_file();
    let whisper_ready = whisper_bin.is_some() && whisper_model_exists;
    let openai_stt_ready = !cfg.stt_base_url.trim().is_empty();

    let piper_bin = resolve_piper_binary(&cfg.piper_bin_path);
    let piper_model_exists = !cfg.piper_model_path.trim().is_empty()
        && Path::new(cfg.piper_model_path.trim()).is_file();
    let piper_ready = piper_bin.is_some() && piper_model_exists;
    let openai_tts_ready = !cfg.tts_base_url.trim().is_empty();

    let active_stt_ready = match normalize_stt_provider(&cfg.stt_provider) {
        "whisper-cli" => whisper_ready,
        "openai-compatible" => openai_stt_ready,
        _ => true, // browser availability is checked live in WebView
    };
    let active_tts_ready = match normalize_tts_provider(&cfg.tts_provider) {
        "piper-cli" => piper_ready,
        "openai-compatible" => openai_tts_ready,
        _ => true,
    };

    let mut notes = Vec::new();
    if cfg.stt_provider == "whisper-cli" {
        if whisper_bin.is_none() {
            notes.push(
                "whisper-cli binary not found; configure whisperBinPath or add whisper-cli to PATH."
                    .to_string(),
            );
        }
        if !whisper_model_exists {
            notes.push(
                "Whisper GGML model file (.bin) not found; configure whisperModelPath."
                    .to_string(),
            );
        }
    } else if cfg.stt_provider == "openai-compatible" && !openai_stt_ready {
        notes.push("OpenAI-compatible STT baseUrl is empty.".to_string());
    }

    if cfg.tts_provider == "piper-cli" {
        if piper_bin.is_none() {
            notes.push("piper binary not found; configure piperBinPath or add piper to PATH.".to_string());
        }
        if !piper_model_exists {
            notes.push("Piper ONNX voice model (.onnx) not found; configure piperModelPath.".to_string());
        }
    } else if cfg.tts_provider == "openai-compatible" && !openai_tts_ready {
        notes.push("OpenAI-compatible TTS baseUrl is empty.".to_string());
    }

    VoiceCapabilitiesReport {
        stt_provider: cfg.stt_provider.clone(),
        tts_provider: cfg.tts_provider.clone(),
        whisper_cli_found: whisper_bin.is_some(),
        whisper_cli_path: whisper_bin.map(|p| p.to_string_lossy().to_string()),
        whisper_model_exists,
        whisper_ready,
        openai_stt_ready,
        active_stt_ready,
        piper_cli_found: piper_bin.is_some(),
        piper_cli_path: piper_bin.map(|p| p.to_string_lossy().to_string()),
        piper_model_exists,
        piper_ready,
        openai_tts_ready,
        active_tts_ready,
        notes,
    }
}

fn spawn_command_for_binary(bin: &Path) -> Command {
    #[cfg(windows)]
    {
        let is_batch = bin
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        if is_batch {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(bin);
            return c;
        }
    }
    Command::new(bin)
}

fn openai_audio_endpoint(base_url: &str, leaf: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with(leaf) {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}{leaf}")
    } else {
        format!("{trimmed}/v1{leaf}")
    }
}

fn build_multipart_transcription_body(
    boundary: &str,
    audio_bytes: &[u8],
    filename: &str,
    mime_type: &str,
    model: &str,
    language: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(audio_bytes.len() + 512);
    let safe_name = filename.replace(['"', '\r', '\n'], "_");
    let safe_mime = mime_type.replace(['\r', '\n'], "");

    // model field
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n"
        )
        .as_bytes(),
    );
    // response_format field
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"response_format\"\r\n\r\njson\r\n"
        )
        .as_bytes(),
    );
    if let Some(lang) = language
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("auto"))
    {
        let short_lang = lang.split(['-', '_']).next().unwrap_or(lang);
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\n{short_lang}\r\n"
            )
            .as_bytes(),
        );
    }
    // file field
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: {safe_mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(audio_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

struct TempFileGuard(Vec<PathBuf>);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

fn parse_whisper_json_transcript(raw_json: &str) -> Option<String> {
    let val = serde_json::from_str::<Value>(raw_json).ok()?;
    if let Some(direct) = val.get("text").and_then(|v| v.as_str()) {
        let trimmed = direct.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(arr) = val.get("transcription").and_then(|v| v.as_array()) {
        let parts: Vec<&str> = arr
            .iter()
            .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    None
}

/// Transcribes uploaded audio bytes (16kHz PCM WAV or standard audio) via the configured STT engine.
pub async fn transcribe_audio(
    cfg: &VoiceConfig,
    audio_bytes: &[u8],
    filename: &str,
    mime_type: &str,
    language_override: Option<&str>,
) -> Result<SttOutcome, (StatusCode, String)> {
    if audio_bytes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "EMPTY_AUDIO: audio payload is empty".to_string(),
        ));
    }
    if audio_bytes.len() > MAX_STT_AUDIO_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("AUDIO_TOO_LARGE: exceeds {} bytes limit", MAX_STT_AUDIO_BYTES),
        ));
    }

    let started = Instant::now();
    let lang = language_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.whisper_language.trim());

    match normalize_stt_provider(&cfg.stt_provider) {
        "whisper-cli" => {
            let bin = resolve_whisper_binary(&cfg.whisper_bin_path).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "WHISPER_BIN_MISSING: whisper-cli executable not found".to_string(),
                )
            })?;
            let model_path = PathBuf::from(cfg.whisper_model_path.trim());
            if cfg.whisper_model_path.trim().is_empty() || !model_path.is_file() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "WHISPER_MODEL_MISSING: model file `{}` does not exist",
                        cfg.whisper_model_path.trim()
                    ),
                ));
            }

            let tag = Uuid::new_v4().simple().to_string();
            let tmp_dir = std::env::temp_dir();
            let wav_path = tmp_dir.join(format!("maple-stt-{tag}.wav"));
            let out_prefix = tmp_dir.join(format!("maple-stt-out-{tag}"));
            let out_json_path = tmp_dir.join(format!("maple-stt-out-{tag}.json"));
            let _guard = TempFileGuard(vec![wav_path.clone(), out_json_path.clone()]);

            fs::write(&wav_path, audio_bytes).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("write temp wav failed: {e}"),
                )
            })?;

            let mut cmd = spawn_command_for_binary(&bin);
            cmd.arg("-m")
                .arg(&model_path)
                .arg("-f")
                .arg(&wav_path)
                .arg("-nt")
                .arg("-oj")
                .arg("-of")
                .arg(&out_prefix);
            if !lang.is_empty() {
                let short_lang = lang.split(['-', '_']).next().unwrap_or(lang);
                cmd.arg("-l").arg(short_lang);
            }
            if !cfg.whisper_use_gpu {
                cmd.arg("--no-gpu");
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let output = tokio::time::timeout(Duration::from_secs(60), cmd.output())
                .await
                .map_err(|_| {
                    (
                        StatusCode::GATEWAY_TIMEOUT,
                        "WHISPER_TIMEOUT: whisper-cli timed out after 60s".to_string(),
                    )
                })?
                .map_err(|e| {
                    (
                        StatusCode::BAD_GATEWAY,
                        format!("WHISPER_EXEC_FAILED: failed to launch whisper-cli: {e}"),
                    )
                })?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err((
                    StatusCode::BAD_GATEWAY,
                    format!(
                        "WHISPER_NON_ZERO: exit={:?} stderr={}",
                        output.status.code(),
                        stderr
                    ),
                ));
            }

            let text = if out_json_path.is_file() {
                let raw_json = fs::read_to_string(&out_json_path).unwrap_or_default();
                parse_whisper_json_transcript(&raw_json)
                    .unwrap_or_else(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
            } else {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            };

            Ok(SttOutcome {
                ok: true,
                text,
                provider: "whisper-cli".to_string(),
                duration_ms: started.elapsed().as_millis() as u64,
                model: model_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string),
            })
        }
        "openai-compatible" => {
            if cfg.stt_base_url.trim().is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "OPENAI_STT_UNCONFIGURED: sttBaseUrl is empty".to_string(),
                ));
            }
            let url = openai_audio_endpoint(&cfg.stt_base_url, "/audio/transcriptions");
            let model = if cfg.stt_model.trim().is_empty() {
                "whisper-1"
            } else {
                cfg.stt_model.trim()
            };
            let boundary = format!("----MapleOSVoice{}", Uuid::new_v4().simple());
            let body = build_multipart_transcription_body(
                &boundary,
                audio_bytes,
                filename,
                mime_type,
                model,
                (!lang.is_empty()).then_some(lang),
            );

            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("http client build failed: {e}"),
                    )
                })?;
            let mut req = client
                .post(&url)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(body);
            if !cfg.stt_api_key.trim().is_empty() {
                req = req.header(
                    reqwest::header::AUTHORIZATION,
                    format!("Bearer {}", cfg.stt_api_key.trim()),
                );
            }

            let resp = req.send().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("OPENAI_STT_REQUEST_FAILED: {e}"),
                )
            })?;
            let status = resp.status();
            let raw_text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err((
                    StatusCode::BAD_GATEWAY,
                    format!("OPENAI_STT_HTTP_{}: {}", status.as_u16(), raw_text),
                ));
            }
            let parsed_text = serde_json::from_str::<Value>(&raw_text)
                .ok()
                .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(|s| s.trim().to_string()))
                .unwrap_or_else(|| raw_text.trim().to_string());

            Ok(SttOutcome {
                ok: true,
                text: parsed_text,
                provider: "openai-compatible".to_string(),
                duration_ms: started.elapsed().as_millis() as u64,
                model: Some(model.to_string()),
            })
        }
        _ => Err((
            StatusCode::BAD_REQUEST,
            "STT_PROVIDER_IS_BROWSER: configure whisper-cli or openai-compatible to use backend /api/voice/stt".to_string(),
        )),
    }
}

/// Synthesizes text into playable audio bytes (`audio/mpeg` or `audio/wav`) via the configured TTS engine.
pub async fn synthesize_speech(
    cfg: &VoiceConfig,
    text: &str,
    voice_override: Option<&str>,
    speed_override: Option<f64>,
) -> Result<TtsAudioOutcome, (StatusCode, String)> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "EMPTY_TEXT: text is required for TTS".to_string(),
        ));
    }
    if clean.chars().count() > MAX_TTS_TEXT_CHARS {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("TEXT_TOO_LONG: exceeds {} chars", MAX_TTS_TEXT_CHARS),
        ));
    }

    let started = Instant::now();
    let voice = voice_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if cfg.tts_voice.trim().is_empty() {
            "alloy"
        } else {
            cfg.tts_voice.trim()
        });
    let speed = speed_override.unwrap_or(cfg.tts_speed).clamp(0.5, 2.0);

    match normalize_tts_provider(&cfg.tts_provider) {
        "openai-compatible" => {
            if cfg.tts_base_url.trim().is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "OPENAI_TTS_UNCONFIGURED: ttsBaseUrl is empty".to_string(),
                ));
            }
            let url = openai_audio_endpoint(&cfg.tts_base_url, "/audio/speech");
            let model = if cfg.tts_model.trim().is_empty() {
                "tts-1"
            } else {
                cfg.tts_model.trim()
            };
            let payload = json!({
                "model": model,
                "input": clean,
                "voice": voice,
                "speed": speed,
                "response_format": "mp3"
            });

            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("http client build failed: {e}"),
                    )
                })?;
            let mut req = client
                .post(&url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(payload.to_string());
            if !cfg.tts_api_key.trim().is_empty() {
                req = req.header(
                    reqwest::header::AUTHORIZATION,
                    format!("Bearer {}", cfg.tts_api_key.trim()),
                );
            }

            let resp = req.send().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("OPENAI_TTS_REQUEST_FAILED: {e}"),
                )
            })?;
            let status = resp.status();
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("audio/mpeg")
                .to_string();
            let bytes = resp.bytes().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("OPENAI_TTS_BODY_READ_FAILED: {e}"),
                )
            })?;
            if !status.is_success() {
                let err_txt = String::from_utf8_lossy(&bytes);
                return Err((
                    StatusCode::BAD_GATEWAY,
                    format!("OPENAI_TTS_HTTP_{}: {}", status.as_u16(), err_txt),
                ));
            }
            if bytes.is_empty() {
                return Err((
                    StatusCode::BAD_GATEWAY,
                    "OPENAI_TTS_EMPTY_AUDIO: upstream returned 0 bytes".to_string(),
                ));
            }

            Ok(TtsAudioOutcome {
                audio_bytes: bytes.to_vec(),
                content_type,
                provider: "openai-compatible".to_string(),
                duration_ms: started.elapsed().as_millis() as u64,
            })
        }
        "piper-cli" => {
            let bin = resolve_piper_binary(&cfg.piper_bin_path).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "PIPER_BIN_MISSING: piper executable not found".to_string(),
                )
            })?;
            let model_path = PathBuf::from(cfg.piper_model_path.trim());
            if cfg.piper_model_path.trim().is_empty() || !model_path.is_file() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "PIPER_MODEL_MISSING: model file `{}` does not exist",
                        cfg.piper_model_path.trim()
                    ),
                ));
            }

            let tag = Uuid::new_v4().simple().to_string();
            let out_wav = std::env::temp_dir().join(format!("maple-tts-{tag}.wav"));
            let _guard = TempFileGuard(vec![out_wav.clone()]);

            let mut cmd = spawn_command_for_binary(&bin);
            cmd.arg("--model")
                .arg(&model_path)
                .arg("--output_file")
                .arg(&out_wav)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = cmd.spawn().map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("PIPER_EXEC_FAILED: failed to spawn piper: {e}"),
                )
            })?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(clean.as_bytes()).await;
                let _ = stdin.write_all(b"\n").await;
                let _ = stdin.shutdown().await;
            }
            let output = tokio::time::timeout(Duration::from_secs(45), child.wait_with_output())
                .await
                .map_err(|_| {
                    (
                        StatusCode::GATEWAY_TIMEOUT,
                        "PIPER_TIMEOUT: piper timed out after 45s".to_string(),
                    )
                })?
                .map_err(|e| {
                    (
                        StatusCode::BAD_GATEWAY,
                        format!("PIPER_WAIT_FAILED: {e}"),
                    )
                })?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err((
                    StatusCode::BAD_GATEWAY,
                    format!("PIPER_NON_ZERO: exit={:?} stderr={}", output.status.code(), stderr),
                ));
            }
            let wav_bytes = fs::read(&out_wav).map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("PIPER_OUTPUT_MISSING: failed reading synthesized wav: {e}"),
                )
            })?;
            if wav_bytes.is_empty() {
                return Err((
                    StatusCode::BAD_GATEWAY,
                    "PIPER_EMPTY_AUDIO: synthesized wav is 0 bytes".to_string(),
                ));
            }

            Ok(TtsAudioOutcome {
                audio_bytes: wav_bytes,
                content_type: "audio/wav".to_string(),
                provider: "piper-cli".to_string(),
                duration_ms: started.elapsed().as_millis() as u64,
            })
        }
        _ => Err((
            StatusCode::BAD_REQUEST,
            "TTS_PROVIDER_IS_BROWSER: configure openai-compatible or piper-cli to use backend /api/voice/tts".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_json_and_multipart_builder_work_deterministically() {
        let json_segments = r#"{"transcription":[{"text":" 你好 "},{"text":"小鹊"}]}"#;
        assert_eq!(
            parse_whisper_json_transcript(json_segments).as_deref(),
            Some("你好 小鹊")
        );
        let json_flat = r#"{"text":"hello maple"}"#;
        assert_eq!(
            parse_whisper_json_transcript(json_flat).as_deref(),
            Some("hello maple")
        );

        let body = build_multipart_transcription_body(
            "bound123",
            b"RIFFdemo",
            "speech.wav",
            "audio/wav",
            "whisper-1",
            Some("zh-CN"),
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"model\"\r\n\r\nwhisper-1"));
        assert!(text.contains("name=\"language\"\r\n\r\nzh"));
        assert!(text.contains("filename=\"speech.wav\""));
        assert!(text.contains("RIFFdemo"));
    }
}
