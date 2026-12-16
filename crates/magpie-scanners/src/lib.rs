pub mod agents_catalog;
pub mod extra_scanners;
pub mod transcript;

pub use agents_catalog::{detect_all_agents, match_process_name, AGENT_CATALOG};

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use magpie_contracts::honesty::{
    enforce_honesty, validate_unified_session, OriginMode, SessionPhase, SessionSource, SourceKind,
    UnifiedSession, UnknownDetail,
};
use magpie_truth::claude::read_claude_truth;
use magpie_truth::codex::read_codex_truth;
use magpie_truth::dsh::read_dsh_truth;
use magpie_truth::opencode::fold_opencode_db_truth;
use magpie_truth::zstd_frames::read_transcript_text;
use magpie_truth::TruthWaiting;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const TITLE_CHARS: usize = 80;
const HEAD_BYTES: usize = 512 * 1024;
const CHECK_IN_LIFETIME_MS: u64 = 20_000;
const ACTIVE_RECENT_MS: u64 = 15 * 60_000;

/// Configuration resolving home and agent roots (respecting test env overrides).
#[derive(Debug, Clone)]
pub struct ScanConfig {
    pub home_dir: PathBuf,
    pub dsh_sessions_dir: PathBuf,
    pub gemini_home: PathBuf,
    pub channel_dir: PathBuf,
    pub environment_id: String,
    pub host_label: String,
}

impl ScanConfig {
    pub fn from_env(environment_id: impl Into<String>, host_label: impl Into<String>) -> Self {
        let home_dir = std::env::var_os("MAGPIE_AGENTS_HOME")
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));

        let dsh_sessions_dir = match std::env::var_os("DSH_HOME") {
            Some(given) => {
                let p = PathBuf::from(given);
                let under = p.join("sessions");
                if under.exists() || !p.exists() {
                    under
                } else {
                    p
                }
            }
            None => home_dir.join(".dsh").join("sessions"),
        };

        let gemini_home = std::env::var_os("GEMINI_CLI_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir.join(".gemini"));

        let channel_dir = std::env::var_os("MAGPIE_HUD_CHANNEL")
            .or_else(|| std::env::var_os("MAGPIE_AGENTS_CHANNEL"))
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir.join(".magpie-agents").join("channel"));

        Self {
            home_dir,
            dsh_sessions_dir,
            gemini_home,
            channel_dir,
            environment_id: environment_id.into(),
            host_label: host_label.into(),
        }
    }
}

/// Scanned session enriched with file/reachability/waiting metadata for API & UI consumers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedSession {
    #[serde(flatten)]
    pub session: UnifiedSession,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub reachable: bool,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<TruthWaiting>,
    pub mtime_ms: u64,
}

/// Installed/active metadata for a discovered AI coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAgent {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub active: bool,
    pub data_dir: String,
    pub wsl_distro: Option<String>,
    #[serde(default)]
    pub scanner: bool,
    #[serde(default)]
    pub host_synced: bool,
}

#[derive(Debug, Clone)]
struct CachedEntry {
    size: u64,
    mtime_ms: u64,
    scanned: ScannedSession,
    fingerprint: String,
    shell_size: u64,
}

/// Stateful flagship scanner caching `(path, size, mtime_ms)` so polls stay stat-fast.
#[derive(Default)]
pub struct FlagshipScanner {
    cache: HashMap<PathBuf, CachedEntry>,
}

fn stat_meta(path: &Path) -> Option<(u64, u64)> {
    let md = fs::metadata(path).ok()?;
    let mtime_ms = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Some((md.len(), mtime_ms))
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

fn read_head_text(path: &Path, max_bytes: usize) -> String {
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let mut buf = Vec::new();
    let _ = (&mut f).take(max_bytes as u64).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn parse_head_lines(text: &str, max_lines: usize) -> Vec<Value> {
    text.lines()
        .take(max_lines)
        .filter_map(|line| {
            let t = line.trim();
            if t.is_empty() {
                None
            } else {
                serde_json::from_str::<Value>(t).ok()
            }
        })
        .collect()
}

fn claude_last_check_in(channel_dir: &Path, session_id: &str) -> Option<u64> {
    if session_id.is_empty()
        || session_id.len() > 128
        || !session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    let path = channel_dir.join("sessions").join(format!("{session_id}.json"));
    let raw = fs::read_to_string(&path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    if val.get("ended").is_some_and(|v| !v.is_null()) {
        return None;
    }
    stat_meta(&path).map(|(_, m)| m)
}

fn claude_user_text(v: &Value) -> String {
    if v.get("type").and_then(|t| t.as_str()) != Some("user") {
        return String::new();
    }
    let c = v.pointer("/message/content");
    if let Some(s) = c.and_then(|x| x.as_str()) {
        return s.to_string();
    }
    if let Some(arr) = c.and_then(|x| x.as_array()) {
        for part in arr {
            if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                if let Some(t) = part.get("text").and_then(|x| x.as_str()) {
                    return t.to_string();
                }
            }
        }
    }
    String::new()
}

fn is_codex_preamble(text: &str) -> bool {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("# agents.md")
        || lower.starts_with("<environment_context>")
        || lower.starts_with("<instructions>")
        || lower.starts_with("<user_instructions>")
        || lower.starts_with("<permissions instructions>")
        || lower.starts_with("<collaboration_mode>")
        || lower.starts_with("<skill>")
}

fn codex_user_text(v: &Value) -> String {
    if v.get("type").and_then(|t| t.as_str()) != Some("response_item") {
        return String::new();
    }
    let Some(p) = v.get("payload") else {
        return String::new();
    };
    if p.get("type").and_then(|t| t.as_str()) != Some("message")
        || p.get("role").and_then(|r| r.as_str()) != Some("user")
    {
        return String::new();
    }
    if let Some(arr) = p.get("content").and_then(|c| c.as_array()) {
        for part in arr {
            if part.get("type").and_then(|t| t.as_str()) == Some("input_text") {
                if let Some(t) = part.get("text").and_then(|x| x.as_str()) {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() && !is_codex_preamble(trimmed) {
                        return trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
                    }
                }
            }
        }
    }
    String::new()
}

fn dsh_user_text(v: &Value) -> String {
    if v.get("type").and_then(|t| t.as_str()) != Some("user/message") {
        return String::new();
    }
    if v.pointer("/data/source/kind").and_then(|k| k.as_str()) != Some("user") {
        return String::new();
    }
    let c = v.pointer("/data/content");
    if let Some(s) = c.and_then(|x| x.as_str()) {
        return s.to_string();
    }
    if let Some(arr) = c.and_then(|x| x.as_array()) {
        for part in arr {
            if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                if let Some(t) = part.get("text").and_then(|x| x.as_str()) {
                    return t.to_string();
                }
            }
        }
    }
    String::new()
}

fn dsh_inbox_text(v: &Value) -> String {
    if v.get("type").and_then(|t| t.as_str()) != Some("agent/inbox/spliced") {
        return String::new();
    }
    let Some(arr) = v.pointer("/data/inserted").and_then(|x| x.as_array()) else {
        return String::new();
    };
    for ins in arr {
        if let Some(content) = ins.get("content").and_then(|c| c.as_array()) {
            for part in content {
                if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                    if let Some(t) = part.get("text").and_then(|x| x.as_str()) {
                        if !t.is_empty() {
                            return t.to_string();
                        }
                    }
                }
            }
        }
    }
    String::new()
}

fn antigravity_user_text(v: &Value) -> String {
    if v.get("type").and_then(|t| t.as_str()) != Some("USER_INPUT") {
        return String::new();
    }
    if v.get("source").and_then(|s| s.as_str()) == Some("SYSTEM") {
        return String::new();
    }
    let Some(raw) = v.get("content").and_then(|c| c.as_str()) else {
        return String::new();
    };
    if let Some(open) = raw.find("<USER_REQUEST>") {
        let after = &raw[open + "<USER_REQUEST>".len()..];
        if let Some(close) = after.find("</USER_REQUEST>") {
            return after[..close].trim().to_string();
        }
    }
    raw.trim().to_string()
}

fn walk_codex_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_codex_files(&p, out);
        } else if p.is_file() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if name.ends_with(".jsonl")
                || name.ends_with(".jsonl.zst")
                || name.ends_with(".jsonl.zstd")
            {
                out.push(p);
            }
        }
    }
}

fn walk_json_files(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_json_files(&p, depth + 1, max_depth, out);
        } else if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(p);
        }
    }
}

fn finalize_session(mut scanned: ScannedSession) -> ScannedSession {
    scanned.session = enforce_honesty(scanned.session);
    debug_assert!(
        validate_unified_session(&scanned.session).is_ok(),
        "scanned session violated honesty invariants: {:?}",
        scanned.session
    );
    scanned
}

impl FlagshipScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Scans all 5 flagship clients (`claude`, `codex`, `dsh`, `antigravity`, `opencode`),
    /// enforcing truth honesty invariants and deduplicating DSH worktree forks.
    pub fn scan_flagship(&mut self, cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
        let mut results = Vec::new();
        results.extend(self.scan_claude(cfg, now_ms));
        results.extend(self.scan_codex(cfg, now_ms));
        results.extend(self.scan_dsh(cfg, now_ms));
        results.extend(self.scan_antigravity(cfg, now_ms));
        results.extend(self.scan_opencode(cfg, now_ms));

        results.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms));
        results
    }

    /// Scans all 27 local AI coding agent clients (5 flagship + 22 extended scanners),
    /// deduplicating by session ID and sorting live sessions before newest `mtime_ms`.
    pub fn scan_all(&mut self, cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
        let mut results = self.scan_flagship(cfg, now_ms);
        let mut seen: HashSet<String> = results.iter().map(|s| s.session.id.clone()).collect();
        for extra in extra_scanners::scan_extra_clients(cfg, now_ms) {
            if seen.insert(extra.session.id.clone()) {
                results.push(extra);
            }
        }
        results.sort_by(|a, b| {
            let a_live = matches!(a.session.phase, SessionPhase::Running | SessionPhase::Waiting);
            let b_live = matches!(b.session.phase, SessionPhase::Running | SessionPhase::Waiting);
            b_live
                .cmp(&a_live)
                .then_with(|| b.mtime_ms.cmp(&a.mtime_ms))
        });
        results
    }

    fn scan_claude(&mut self, cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
        let root = cfg.home_dir.join(".claude").join("projects");
        let Ok(projs) = fs::read_dir(&root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for proj in projs.flatten() {
            let proj_path = proj.path();
            if !proj_path.is_dir() {
                continue;
            }
            let proj_name = proj.file_name().to_string_lossy().into_owned();
            let Ok(files) = fs::read_dir(&proj_path) else {
                continue;
            };
            for file_entry in files.flatten() {
                let file_path = file_entry.path();
                if !file_path.is_file()
                    || file_path.extension().and_then(|e| e.to_str()) != Some("jsonl")
                {
                    continue;
                }
                let id = file_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                let (size, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));

                let mut base = if let Some(hit) = self
                    .cache
                    .get(&file_path)
                    .filter(|c| c.size == size && c.mtime_ms == mtime_ms)
                {
                    hit.scanned.clone()
                } else {
                    let head = read_head_text(&file_path, HEAD_BYTES);
                    let mut title = String::new();
                    for j in parse_head_lines(&head, 80) {
                        title = claude_user_text(&j);
                        if !title.is_empty() {
                            break;
                        }
                    }
                    let truth = read_claude_truth(&file_path, Some(now_ms as i64));
                    let (project_path, phase, source, unknown, rule, waiting) = if let Some(tr) = truth {
                        let resolved_path = if tr.cwd.is_empty() {
                            proj_name.clone()
                        } else {
                            tr.cwd
                        };
                        let obs = tr
                            .last_event_at
                            .map(|t| t.max(0) as u64)
                            .unwrap_or(mtime_ms);
                        (
                            resolved_path,
                            tr.phase,
                            SessionSource {
                                kind: tr.source_kind,
                                verified: tr.verified,
                                observed_at: obs,
                            },
                            tr.unknown_reason.map(|r| UnknownDetail { reason: r }),
                            Some(tr.rule),
                            tr.waiting,
                        )
                    } else {
                        (
                            proj_name.clone(),
                            SessionPhase::Unknown,
                            SessionSource {
                                kind: SourceKind::Mtime,
                                verified: false,
                                observed_at: mtime_ms,
                            },
                            Some(UnknownDetail {
                                reason: "no-truth-source".to_string(),
                            }),
                            None,
                            None,
                        )
                    };
                    let scanned = ScannedSession {
                        session: UnifiedSession {
                            id: id.clone(),
                            environment_id: cfg.environment_id.clone(),
                            host_label: cfg.host_label.clone(),
                            client: "claude".to_string(),
                            origin_mode: OriginMode::AttachedExternal,
                            title: truncate_chars(&title, TITLE_CHARS),
                            project_path,
                            worktree_path: None,
                            phase,
                            source,
                            unknown,
                            last_seq: 0,
                            updated_at: mtime_ms,
                        },
                        file: Some(file_path.to_string_lossy().into_owned()),
                        reachable: false,
                        reason: "Claude Code JSONL 转录监控中；可通过受管 --resume 或插件投递回复。".to_string(),
                        rule,
                        waiting,
                        mtime_ms,
                    };
                    self.cache.insert(
                        file_path.clone(),
                        CachedEntry {
                            size,
                            mtime_ms,
                            scanned: scanned.clone(),
                            fingerprint: String::new(),
                            shell_size: size,
                        },
                    );
                    scanned
                };

                // Presence / registry check-in is live state (not cached by transcript mtime)
                if let Some(checked_at) = claude_last_check_in(&cfg.channel_dir, &id) {
                    let online = now_ms.saturating_sub(checked_at) < CHECK_IN_LIFETIME_MS;
                    if base.session.source.kind != SourceKind::Transcript {
                        base.session.source = SessionSource {
                            kind: SourceKind::Registry,
                            verified: false,
                            observed_at: checked_at,
                        };
                        base.session.phase = SessionPhase::Unknown;
                        base.session.unknown = Some(UnknownDetail {
                            reason: "no-truth-source".to_string(),
                        });
                    }
                    base.reachable = online;
                    base.reason = if online {
                        "Claude 插件已签到，可投递消息。".to_string()
                    } else {
                        "Claude 插件签到已过期。".to_string()
                    };
                }
                out.push(finalize_session(base));
            }
        }
        out
    }

    fn scan_codex(&mut self, cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
        let root = cfg.home_dir.join(".codex").join("sessions");
        if !root.exists() {
            return Vec::new();
        }
        let mut files = Vec::new();
        walk_codex_files(&root, &mut files);

        let mut out = Vec::new();
        for file_path in files {
            let (size, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));
            if let Some(hit) = self
                .cache
                .get(&file_path)
                .filter(|c| c.size == size && c.mtime_ms == mtime_ms)
            {
                out.push(finalize_session(hit.scanned.clone()));
                continue;
            }

            let head_text = read_transcript_text(&file_path, HEAD_BYTES).unwrap_or_default();
            let mut session_id = String::new();
            let mut cwd = String::new();
            let mut title = String::new();
            for j in parse_head_lines(&head_text, 80) {
                if session_id.is_empty()
                    && j.get("type").and_then(|t| t.as_str()) == Some("session_meta")
                {
                    if let Some(id) = j.pointer("/payload/id").and_then(|v| v.as_str()) {
                        session_id = id.to_string();
                    }
                    if let Some(c) = j.pointer("/payload/cwd").and_then(|v| v.as_str()) {
                        cwd = c.to_string();
                    }
                }
                if title.is_empty() {
                    title = codex_user_text(&j);
                }
                if !session_id.is_empty() && !title.is_empty() {
                    break;
                }
            }
            if session_id.is_empty() {
                let name = file_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                session_id = name
                    .trim_end_matches(".zstd")
                    .trim_end_matches(".zst")
                    .trim_end_matches(".jsonl")
                    .to_string();
            }

            let truth = read_codex_truth(&file_path, Some(now_ms as i64));
            let scanned = ScannedSession {
                session: UnifiedSession {
                    id: if let Some(tid) = truth.session_id.clone() {
                        tid
                    } else {
                        session_id
                    },
                    environment_id: cfg.environment_id.clone(),
                    host_label: cfg.host_label.clone(),
                    client: "codex".to_string(),
                    origin_mode: OriginMode::AttachedExternal,
                    title: truncate_chars(&title, TITLE_CHARS),
                    project_path: if cwd.is_empty() { truth.cwd } else { cwd },
                    worktree_path: None,
                    phase: truth.phase,
                    source: SessionSource {
                        kind: truth.source_kind,
                        verified: truth.verified,
                        observed_at: truth
                            .last_event_at
                            .map(|t| t.max(0) as u64)
                            .unwrap_or(mtime_ms),
                    },
                    unknown: truth
                        .unknown_reason
                        .map(|r| UnknownDetail { reason: r }),
                    last_seq: truth.last_seq.unwrap_or(0).max(0) as u64,
                    updated_at: mtime_ms,
                },
                file: Some(file_path.to_string_lossy().into_owned()),
                reachable: true,
                reason: "Codex 经自身队列收消息，无需插件。".to_string(),
                rule: Some(truth.rule),
                waiting: truth.waiting,
                mtime_ms,
            };

            self.cache.insert(
                file_path,
                CachedEntry {
                    size,
                    mtime_ms,
                    scanned: scanned.clone(),
                    fingerprint: String::new(),
                    shell_size: size,
                },
            );
            out.push(finalize_session(scanned));
        }
        out
    }

    fn scan_dsh(&mut self, cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
        let root = &cfg.dsh_sessions_dir;
        if !root.exists() {
            return Vec::new();
        }
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        if let Ok(entries) = fs::read_dir(root) {
            for proj in entries.flatten() {
                let p = proj.path();
                let name = proj.file_name().to_string_lossy().into_owned();
                if p.is_file() && name.ends_with(".jsonl") {
                    files.push((p, name.trim_end_matches(".jsonl").to_string()));
                    continue;
                }
                if p.is_dir() {
                    if let Ok(session_dirs) = fs::read_dir(&p) {
                        for sd in session_dirs.flatten() {
                            let s_path = sd.path();
                            if !s_path.is_dir() {
                                continue;
                            }
                            let fallback_id = sd.file_name().to_string_lossy().into_owned();
                            if let Ok(inner) = fs::read_dir(&s_path) {
                                for f in inner.flatten() {
                                    let fp = f.path();
                                    let fname =
                                        fp.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                                    if fname.ends_with(".jsonl") || fname.ends_with(".jsonl.zstd") {
                                        files.push((fp, fallback_id.clone()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut raw_entries: Vec<CachedEntry> = Vec::new();
        for (file_path, fallback_id) in files {
            let (size, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));
            if let Some(hit) = self
                .cache
                .get(&file_path)
                .filter(|c| c.size == size && c.mtime_ms == mtime_ms)
            {
                raw_entries.push(hit.clone());
                continue;
            }

            let head_text = read_transcript_text(&file_path, HEAD_BYTES).unwrap_or_default();
            let mut id = String::new();
            let mut project = String::new();
            let mut title_user = String::new();
            let mut title_own = String::new();
            let mut title_inbox = String::new();

            for j in parse_head_lines(&head_text, 120) {
                let ty = j.get("type").and_then(|v| v.as_str()).unwrap_or_default();
                if id.is_empty() && ty == "session" {
                    if let Some(sid) = j.get("id").and_then(|v| v.as_str()) {
                        id = sid.to_string();
                    }
                    if let Some(cwd) = j.get("cwd").and_then(|v| v.as_str()) {
                        project = cwd.to_string();
                    }
                    continue;
                }
                if title_user.is_empty() {
                    title_user = dsh_user_text(&j);
                }
                if ty == "session/title" {
                    if let Some(t) = j.pointer("/data/title").and_then(|v| v.as_str()) {
                        if !t.is_empty() {
                            title_own = t.to_string();
                        }
                    }
                }
                if title_inbox.is_empty() {
                    title_inbox = dsh_inbox_text(&j);
                }
            }

            let truth = read_dsh_truth(&file_path, Some(now_ms as i64));
            let title = truth
                .title
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| (!title_own.is_empty()).then_some(title_own))
                .or_else(|| (!title_user.is_empty()).then_some(title_user.clone()))
                .unwrap_or_else(|| title_inbox.clone());
            let fingerprint_src = if !title_user.is_empty() {
                title_user
            } else {
                title_inbox
            };
            let fingerprint = truncate_chars(&fingerprint_src, 60);

            let final_id = truth
                .session_id
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| (!id.is_empty()).then_some(id))
                .unwrap_or(fallback_id);
            let final_project = if !truth.cwd.is_empty() {
                truth.cwd.clone()
            } else {
                project
            };

            let scanned = ScannedSession {
                session: UnifiedSession {
                    id: final_id,
                    environment_id: cfg.environment_id.clone(),
                    host_label: cfg.host_label.clone(),
                    client: "dsh".to_string(),
                    origin_mode: OriginMode::AttachedExternal,
                    title: truncate_chars(&title, TITLE_CHARS),
                    project_path: final_project,
                    worktree_path: None,
                    phase: truth.phase,
                    source: SessionSource {
                        kind: truth.source_kind,
                        verified: truth.verified,
                        observed_at: truth
                            .last_event_at
                            .map(|t| t.max(0) as u64)
                            .unwrap_or(mtime_ms),
                    },
                    unknown: truth.unknown_reason.map(|r| UnknownDetail { reason: r }),
                    last_seq: truth.last_seq.unwrap_or(0).max(0) as u64,
                    updated_at: mtime_ms,
                },
                file: Some(file_path.to_string_lossy().into_owned()),
                reachable: true,
                reason: "DSH 通道支持实时审批与会话提示。".to_string(),
                rule: Some(truth.rule),
                waiting: truth.waiting,
                mtime_ms,
            };

            let cached = CachedEntry {
                size,
                mtime_ms,
                scanned,
                fingerprint,
                shell_size: size,
            };
            self.cache.insert(file_path, cached.clone());
            raw_entries.push(cached);
        }

        // Dedupe DSH forks sharing (project_path, fingerprint) and skip empty worktree shells
        let mut by_fork: HashMap<(String, String), CachedEntry> = HashMap::new();
        let mut ungrouped: Vec<CachedEntry> = Vec::new();
        for item in raw_entries {
            let is_live = matches!(
                item.scanned.session.phase,
                SessionPhase::Running | SessionPhase::Waiting
            );
            if !is_live
                && item.scanned.session.title.is_empty()
                && item.shell_size > 0
                && item.shell_size <= 4096
            {
                continue;
            }
            if !item.fingerprint.is_empty() {
                let key = (
                    item.scanned.session.project_path.clone(),
                    item.fingerprint.clone(),
                );
                match by_fork.get(&key) {
                    Some(prev) if prev.mtime_ms >= item.mtime_ms => {}
                    _ => {
                        by_fork.insert(key, item);
                    }
                }
            } else {
                ungrouped.push(item);
            }
        }

        by_fork
            .into_values()
            .chain(ungrouped)
            .map(|e| finalize_session(e.scanned))
            .collect()
    }

    fn scan_antigravity(&mut self, cfg: &ScanConfig, _now_ms: u64) -> Vec<ScannedSession> {
        let mut out = Vec::new();
        for variant in ["antigravity", "antigravity-cli", "antigravity-ide"] {
            let brain = cfg.gemini_home.join(variant).join("brain");
            let Ok(entries) = fs::read_dir(&brain) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let conv_id = entry.file_name().to_string_lossy().into_owned();
                let transcript = p
                    .join(".system_generated")
                    .join("logs")
                    .join("transcript.jsonl");
                if !transcript.exists() {
                    continue;
                }
                let (size, mtime_ms) = stat_meta(&transcript).unwrap_or((0, 0));
                if let Some(hit) = self
                    .cache
                    .get(&transcript)
                    .filter(|c| c.size == size && c.mtime_ms == mtime_ms)
                {
                    out.push(finalize_session(hit.scanned.clone()));
                    continue;
                }

                let head = read_head_text(&transcript, HEAD_BYTES);
                let mut title = String::new();
                for j in parse_head_lines(&head, 80) {
                    title = antigravity_user_text(&j);
                    if !title.is_empty() {
                        break;
                    }
                }

                let scanned = ScannedSession {
                    session: UnifiedSession {
                        id: format!("antigravity:{conv_id}"),
                        environment_id: cfg.environment_id.clone(),
                        host_label: cfg.host_label.clone(),
                        client: "antigravity".to_string(),
                        origin_mode: OriginMode::AttachedExternal,
                        title: truncate_chars(&title, TITLE_CHARS),
                        project_path: String::new(),
                        worktree_path: None,
                        phase: SessionPhase::Unknown,
                        source: SessionSource {
                            kind: SourceKind::Mtime,
                            verified: false,
                            observed_at: mtime_ms,
                        },
                        unknown: Some(UnknownDetail {
                            reason: "no-truth-source".to_string(),
                        }),
                        last_seq: 0,
                        updated_at: mtime_ms,
                    },
                    file: Some(transcript.to_string_lossy().into_owned()),
                    reachable: false,
                    reason: "Antigravity 仅支持只读监控（无投递队列）。".to_string(),
                    rule: None,
                    waiting: None,
                    mtime_ms,
                };
                self.cache.insert(
                    transcript,
                    CachedEntry {
                        size,
                        mtime_ms,
                        scanned: scanned.clone(),
                        fingerprint: String::new(),
                        shell_size: size,
                    },
                );
                out.push(finalize_session(scanned));
            }
        }
        out
    }

    fn scan_opencode(&mut self, cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
        let mut out = Vec::new();
        let mut seen_ids = HashSet::new();

        // 1. SQLite store (~/.local/share/opencode/opencode.db)
        let db_path = cfg
            .home_dir
            .join(".local")
            .join("share")
            .join("opencode")
            .join("opencode.db");
        if db_path.exists() {
            if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT id, COALESCE(title, ''), COALESCE(directory, ''), COALESCE(time_updated, time_created, 0) \
                     FROM session WHERE parent_id IS NULL ORDER BY time_updated DESC LIMIT 25",
                ) {
                    if let Ok(rows) = stmt.query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)?,
                        ))
                    }) {
                        for row in rows.flatten() {
                            let (sid, title, cwd, raw_ts) = row;
                            let ts_ms = if raw_ts > 0 && raw_ts < 100_000_000_000 {
                                (raw_ts * 1000) as u64
                            } else {
                                raw_ts.max(0) as u64
                            };
                            let truth = fold_opencode_db_truth(
                                &conn,
                                &sid,
                                now_ms as i64,
                                ts_ms as i64,
                            );
                            seen_ids.insert(sid.clone());
                            out.push(finalize_session(ScannedSession {
                                session: UnifiedSession {
                                    id: format!("opencode:{sid}"),
                                    environment_id: cfg.environment_id.clone(),
                                    host_label: cfg.host_label.clone(),
                                    client: "opencode".to_string(),
                                    origin_mode: OriginMode::AttachedExternal,
                                    title: truncate_chars(&title, TITLE_CHARS),
                                    project_path: cwd,
                                    worktree_path: None,
                                    phase: truth.phase,
                                    source: SessionSource {
                                        kind: truth.source_kind,
                                        verified: truth.verified,
                                        observed_at: truth.last_ms.max(0) as u64,
                                    },
                                    unknown: truth
                                        .unknown_reason
                                        .map(|r| UnknownDetail { reason: r }),
                                    last_seq: 0,
                                    updated_at: ts_ms,
                                },
                                file: Some(db_path.to_string_lossy().into_owned()),
                                reachable: true,
                                reason: "OpenCode CLI 会话就绪，支持发消息与继续会话。".to_string(),
                                rule: truth.rule,
                                waiting: None,
                                mtime_ms: ts_ms,
                            }));
                        }
                    }
                }
            }
        }

        // 2. Legacy JSON sessions (~/.local/share/opencode/storage/session/**/*.json)
        let legacy_root = cfg
            .home_dir
            .join(".local")
            .join("share")
            .join("opencode")
            .join("storage")
            .join("session");
        if legacy_root.exists() {
            let mut files = Vec::new();
            walk_json_files(&legacy_root, 0, 2, &mut files);
            for file_path in files {
                let (size, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));
                let raw = fs::read_to_string(&file_path).unwrap_or_default();
                let Ok(j) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                if j.get("parentID").is_some_and(|v| !v.is_null())
                    || j.get("parent_id").is_some_and(|v| !v.is_null())
                {
                    continue;
                }
                let id = j
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| {
                        file_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or_default()
                            .to_string()
                    });
                if seen_ids.contains(&id) {
                    continue;
                }
                let title = j
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let cwd = j
                    .get("directory")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let _ = size;
                out.push(finalize_session(ScannedSession {
                    session: UnifiedSession {
                        id: format!("opencode:{id}"),
                        environment_id: cfg.environment_id.clone(),
                        host_label: cfg.host_label.clone(),
                        client: "opencode".to_string(),
                        origin_mode: OriginMode::AttachedExternal,
                        title: truncate_chars(&title, TITLE_CHARS),
                        project_path: cwd,
                        worktree_path: None,
                        phase: SessionPhase::Unknown,
                        source: SessionSource {
                            kind: SourceKind::Mtime,
                            verified: false,
                            observed_at: mtime_ms,
                        },
                        unknown: Some(UnknownDetail {
                            reason: "no-truth-source".to_string(),
                        }),
                        last_seq: 0,
                        updated_at: mtime_ms,
                    },
                    file: Some(file_path.to_string_lossy().into_owned()),
                    reachable: true,
                    reason: "OpenCode CLI 会话就绪。".to_string(),
                    rule: None,
                    waiting: None,
                    mtime_ms,
                }));
            }
        }

        out
    }
}

/// Detects installation and recent activity of the 5 flagship clients (plus `~/.config/magpie/{applied,wsl}.json`).
pub fn detect_flagship_agents(cfg: &ScanConfig, now_ms: u64) -> Vec<DetectedAgent> {
    let specs: [(&str, &str, PathBuf); 5] = [
        ("claude", "Claude Code", cfg.home_dir.join(".claude")),
        ("codex", "Codex", cfg.home_dir.join(".codex")),
        ("dsh", "DeepSeek Harness", cfg.dsh_sessions_dir.clone()),
        (
            "antigravity",
            "Antigravity",
            cfg.gemini_home.join("antigravity"),
        ),
        (
            "opencode",
            "OpenCode",
            cfg.home_dir.join(".local").join("share").join("opencode"),
        ),
    ];

    let mut out: Vec<DetectedAgent> = specs
        .into_iter()
        .map(|(id, name, dir)| {
            let installed = dir.exists();
            let active = stat_meta(&dir)
                .map(|(_, m)| now_ms.saturating_sub(m) < ACTIVE_RECENT_MS)
                .unwrap_or(false);
            DetectedAgent {
                id: id.to_string(),
                name: name.to_string(),
                installed,
                active,
                data_dir: dir.to_string_lossy().into_owned(),
                wsl_distro: None,
                scanner: true,
                host_synced: false,
            }
        })
        .collect();

    // Merge optional host-synced ~/.config/magpie/wsl.json entries if present
    let wsl_file = cfg.home_dir.join(".config").join("magpie").join("wsl.json");
    if let Ok(raw) = fs::read_to_string(&wsl_file) {
        if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) {
            for item in items {
                let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                out.push(DetectedAgent {
                    id: id.to_string(),
                    name: item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(id)
                        .to_string(),
                    installed: true,
                    active: false,
                    data_dir: item
                        .get("dataDir")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    wsl_distro: item
                        .get("distro")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    scanner: false,
                    host_synced: true,
                });
            }
        }
    }

    out.sort_by(|a, b| b.installed.cmp(&a.installed).then_with(|| a.id.cmp(&b.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("magpie-scan-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scans_all_5_flagship_clients_with_strict_honesty() {
        let home = temp_dir("5clients");
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        // 1. Claude session + live check-in
        let claude_proj = home.join(".claude").join("projects").join("demo-proj");
        fs::create_dir_all(&claude_proj).unwrap();
        fs::write(
            claude_proj.join("cc-sess-1.jsonl"),
            r#"{"type":"user","message":{"role":"user","content":"Fix login flow"}}"#,
        )
        .unwrap();
        let ch_sessions = home.join(".magpie-agents").join("channel").join("sessions");
        fs::create_dir_all(&ch_sessions).unwrap();
        fs::write(ch_sessions.join("cc-sess-1.json"), format!(r#"{{"at":{now_ms}}}"#)).unwrap();

        // 2. Codex session (plain jsonl)
        let codex_dir = home.join(".codex").join("sessions").join("2026").join("12").join("08");
        fs::create_dir_all(&codex_dir).unwrap();
        fs::write(
            codex_dir.join("rollout-1.jsonl"),
            concat!(
                r#"{"ordinal":1,"type":"session_meta","timestamp":"2026-12-08T10:00:00Z","payload":{"id":"cx-sess-1","cwd":"E:/repo/demo"}}"#,
                "\n",
                r#"{"ordinal":2,"type":"response_item","timestamp":"2026-12-08T10:00:01Z","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>skip</environment_context>"},{"type":"input_text","text":"Audit cargo build"}]}}"#,
                "\n",
                r#"{"ordinal":3,"type":"event_msg","timestamp":"2026-12-08T10:00:02Z","payload":{"type":"task_started","turn_id":"t1"}}"#,
                "\n"
            ),
        )
        .unwrap();

        // 3. DSH v4 session with fork dedupe
        let dsh_s1 = home.join(".dsh").join("sessions").join("projA").join("dsh-1");
        let dsh_s2 = home.join(".dsh").join("sessions").join("projA").join("dsh-2");
        fs::create_dir_all(&dsh_s1).unwrap();
        fs::create_dir_all(&dsh_s2).unwrap();
        let dsh_lines = concat!(
            r#"{"seq":1,"type":"session","id":"dsh-1","cwd":"E:/repo/dsh"}"#,
            "\n",
            r#"{"seq":2,"type":"user/message","time":1792000001000,"data":{"source":{"kind":"user"},"content":"Build desktop installer"}}"#,
            "\n",
            r#"{"seq":3,"type":"turn/start","time":1792000002000,"data":{"turn":1}}"#,
            "\n",
            r#"{"seq":4,"type":"approval/asked","time":1792000003000,"data":{"id":"ask_dsh_1","toolName":"Bash","callId":"c1"}}"#,
            "\n"
        );
        fs::write(dsh_s1.join("session.v4.jsonl"), dsh_lines).unwrap();
        fs::write(
            dsh_s2.join("session.v4.jsonl"),
            dsh_lines.replace("\"dsh-1\"", "\"dsh-2\""),
        )
        .unwrap();

        // 4. Antigravity
        let agy_logs = home
            .join(".gemini")
            .join("antigravity")
            .join("brain")
            .join("agy-conv-1")
            .join(".system_generated")
            .join("logs");
        fs::create_dir_all(&agy_logs).unwrap();
        fs::write(
            agy_logs.join("transcript.jsonl"),
            r#"{"type":"USER_INPUT","source":"USER","content":"<USER_REQUEST>Design HUD tokens</USER_REQUEST>"}"#,
        )
        .unwrap();

        // 5. OpenCode SQLite
        let oc_dir = home.join(".local").join("share").join("opencode");
        fs::create_dir_all(&oc_dir).unwrap();
        let oc_conn = Connection::open(oc_dir.join("opencode.db")).unwrap();
        oc_conn
            .execute_batch(
                "CREATE TABLE session (id TEXT PRIMARY KEY, parent_id TEXT, title TEXT, directory TEXT, time_created INTEGER, time_updated INTEGER);
                 CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT);
                 CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, time_updated INTEGER, data TEXT);",
            )
            .unwrap();
        oc_conn
            .execute(
                "INSERT INTO session VALUES ('oc-1', NULL, 'Refactor UI', 'E:/repo/ui', ?1, ?1)",
                [now_ms as i64 - 2000],
            )
            .unwrap();
        oc_conn
            .execute(
                "INSERT INTO message VALUES ('m1', 'oc-1', ?1, ?1, ?2)",
                (now_ms as i64 - 1000, r#"{"role":"user"}"#),
            )
            .unwrap();
        drop(oc_conn);

        let cfg = ScanConfig {
            home_dir: home.clone(),
            dsh_sessions_dir: home.join(".dsh").join("sessions"),
            gemini_home: home.join(".gemini"),
            channel_dir: home.join(".magpie-agents").join("channel"),
            environment_id: "env_test".to_string(),
            host_label: "test-pc".to_string(),
        };

        let mut scanner = FlagshipScanner::new();
        let sessions = scanner.scan_flagship(&cfg, now_ms);
        assert_eq!(sessions.len(), 5, "expected 5 deduped flagship sessions, got {sessions:?}");

        let claude = sessions.iter().find(|s| s.session.client == "claude").unwrap();
        assert_eq!(claude.session.phase, SessionPhase::Unknown);
        assert_eq!(claude.session.source.kind, SourceKind::Registry);
        assert!(claude.reachable);

        let codex = sessions.iter().find(|s| s.session.client == "codex").unwrap();
        assert_eq!(codex.session.title, "Audit cargo build");

        let dsh = sessions.iter().find(|s| s.session.client == "dsh").unwrap();
        assert_eq!(dsh.session.phase, SessionPhase::Waiting);

        let agy = sessions.iter().find(|s| s.session.client == "antigravity").unwrap();
        assert_eq!(agy.session.source.kind, SourceKind::Mtime);
        assert_eq!(agy.session.phase, SessionPhase::Unknown);
        assert_eq!(agy.session.title, "Design HUD tokens");

        let oc = sessions.iter().find(|s| s.session.client == "opencode").unwrap();
        assert_eq!(oc.session.phase, SessionPhase::Running);

        let agents = detect_flagship_agents(&cfg, now_ms);
        assert_eq!(agents.iter().filter(|a| a.installed).count(), 5);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn scans_extended_22_clients_and_108_agents_with_wsl_sync_and_honesty() {
        assert!(AGENT_CATALOG.len() >= 105, "catalog count: {}", AGENT_CATALOG.len());
        assert_eq!(match_process_name("C:\\Tools\\Codex.exe"), Some("codex"));
        assert_eq!(match_process_name("claudeweb.exe"), None);

        let home = temp_dir("extra22");
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        // 1. Gemini structured chat -> verified Waiting
        let gem_chats = home.join(".gemini").join("tmp").join("repo-g").join("chats");
        fs::create_dir_all(&gem_chats).unwrap();
        fs::write(
            gem_chats.join("session-1.json"),
            format!(
                r#"{{"sessionId":"gem-1","title":"Check PR","lastUpdated":{},"messages":[{{"type":"gemini","toolCalls":[{{"id":"tc1","name":"shell","status":"awaiting_approval"}}]}}]}}"#,
                now_ms - 500
            ),
        )
        .unwrap();

        // 2. Qwen transcript -> verified Running
        let qw_chats = home.join(".qwen").join("projects").join("proj-q").join("chats");
        fs::create_dir_all(&qw_chats).unwrap();
        fs::write(
            qw_chats.join("qw-1.jsonl"),
            format!(
                r#"{{"type":"user","cwd":"/repo/q","timestamp":{},"message":{{"role":"user","parts":[{{"text":"Write unit tests"}}]}}}}"#,
                now_ms - 500
            ),
        )
        .unwrap();

        // 3. CodeBuddy & Cline & Kilo (strict mtime -> unknown)
        let cb_dir = home.join(".codebuddy").join("projects").join("p-cb");
        fs::create_dir_all(&cb_dir).unwrap();
        fs::write(
            cb_dir.join("cb-1.jsonl"),
            r#"{"role":"user","cwd":"/repo/cb","content":"Refactor helper"}"#,
        )
        .unwrap();

        let cline_dir = home.join(".cline").join("data").join("sessions").join("cl-1");
        fs::create_dir_all(&cline_dir).unwrap();
        fs::write(
            cline_dir.join("cl-1.json"),
            r#"{"title":"Add OAuth","cwd":"/repo/cl"}"#,
        )
        .unwrap();

        let kilo_dir = home.join(".local").join("share").join("kilo");
        fs::create_dir_all(&kilo_dir).unwrap();
        let kconn = Connection::open(kilo_dir.join("kilo.db")).unwrap();
        kconn
            .execute_batch("CREATE TABLE session (id TEXT PRIMARY KEY, title TEXT, directory TEXT, time_updated INTEGER); INSERT INTO session VALUES ('k-1', 'Fix CLI', '/repo/k', 1765200000000);")
            .unwrap();
        drop(kconn);

        // 4. WSL sync fixture
        let mp_dir = home.join(".config").join("magpie");
        fs::create_dir_all(&mp_dir).unwrap();
        fs::write(
            mp_dir.join("wsl.json"),
            r#"{"Ubuntu-24.04":{"name":"Ubuntu-24.04","root":"\\\\wsl$\\Ubuntu-24.04","home":"/home/dev","has":{"bin:claude":true}}}"#,
        )
        .unwrap();

        let cfg = ScanConfig {
            home_dir: home.clone(),
            dsh_sessions_dir: home.join(".dsh").join("sessions"),
            gemini_home: home.join(".gemini"),
            channel_dir: home.join(".magpie-agents").join("channel"),
            environment_id: "env_test".to_string(),
            host_label: "test-pc".to_string(),
        };

        let mut scanner = FlagshipScanner::new();
        let all = scanner.scan_all(&cfg, now_ms);
        assert!(all.iter().any(|s| s.session.client == "gemini" && s.session.phase == SessionPhase::Waiting));
        assert!(all.iter().any(|s| s.session.client == "qwen" && s.session.phase == SessionPhase::Running));
        for client in ["codebuddy", "cline", "kilo"] {
            let s = all.iter().find(|x| x.session.client == client).expect(client);
            assert_eq!(s.session.source.kind, SourceKind::Mtime);
            assert_eq!(s.session.phase, SessionPhase::Unknown);
            assert_eq!(
                s.session.unknown.as_ref().map(|u| u.reason.as_str()),
                Some("no-truth-source")
            );
        }

        let catalog = detect_all_agents(&cfg, now_ms);
        assert!(catalog.len() >= 109, "expected 108 static + WSL entry, got {}", catalog.len());
        assert!(catalog.iter().any(|a| a.id == "claude@wsl:Ubuntu-24.04" && a.installed));

        let _ = fs::remove_dir_all(&home);
    }
}
