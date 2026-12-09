use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::DateTime;
use magpie_contracts::honesty::{
    enforce_honesty, OriginMode, SessionPhase, SessionSource, SourceKind, UnifiedSession,
    UnknownDetail,
};
use magpie_truth::extra::{fold_gemini_session, fold_qwen_transcript};
use magpie_truth::opencode::fold_opencode_db_truth;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::{
    parse_head_lines, read_head_text, stat_meta, truncate_chars, ScanConfig,
    ScannedSession, HEAD_BYTES, TITLE_CHARS,
};

fn to_ms_value(v: Option<&Value>) -> u64 {
    let Some(val) = v else {
        return 0;
    };
    if let Some(n) = val.as_i64() {
        if n <= 0 {
            return 0;
        }
        return (if n < 100_000_000_000 { n * 1000 } else { n }) as u64;
    }
    if let Some(f) = val.as_f64() {
        if !f.is_finite() || f <= 0.0 {
            return 0;
        }
        let n = f.round() as i64;
        return (if n < 100_000_000_000 { n * 1000 } else { n }) as u64;
    }
    if let Some(s) = val.as_str() {
        if let Ok(n) = s.trim().parse::<i64>() {
            if n > 0 {
                return (if n < 100_000_000_000 { n * 1000 } else { n }) as u64;
            }
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(s.trim()) {
            return dt.timestamp_millis().max(0) as u64;
        }
    }
    0
}

fn extract_text_from_value(v: Option<&Value>) -> String {
    let Some(val) = v else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    if let Some(arr) = val.as_array() {
        for part in arr {
            if let Some(s) = part.as_str().filter(|x| !x.trim().is_empty()) {
                return s.to_string();
            }
            if let Some(s) = part.get("text").and_then(|x| x.as_str()).filter(|x| !x.trim().is_empty()) {
                return s.to_string();
            }
            if let Some(s) = part
                .get("content")
                .and_then(|x| x.as_str())
                .filter(|x| !x.trim().is_empty())
            {
                return s.to_string();
            }
        }
    }
    if let Some(obj) = val.as_object() {
        if let Some(s) = obj.get("text").and_then(|x| x.as_str()) {
            return s.to_string();
        }
        if let Some(parts) = obj.get("parts") {
            let t = extract_text_from_value(Some(parts));
            if !t.is_empty() {
                return t;
            }
        }
        if let Some(inner) = obj.get("content") {
            return extract_text_from_value(Some(inner));
        }
    }
    String::new()
}

fn make_mtime_session(
    cfg: &ScanConfig,
    client: &str,
    id: &str,
    file: &Path,
    title: &str,
    project: &str,
    mtime_ms: u64,
    reason: &str,
) -> ScannedSession {
    let sess = enforce_honesty(UnifiedSession {
        id: format!("{client}:{id}"),
        environment_id: cfg.environment_id.clone(),
        host_label: cfg.host_label.clone(),
        client: client.to_string(),
        origin_mode: OriginMode::AttachedExternal,
        title: truncate_chars(title, TITLE_CHARS),
        project_path: project.trim().to_string(),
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
    });
    ScannedSession {
        session: sess,
        file: Some(file.to_string_lossy().into_owned()),
        reachable: false,
        reason: reason.to_string(),
        rule: None,
        waiting: None,
        mtime_ms,
    }
}

fn scan_gemini(cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
    let root = cfg.gemini_home.join("tmp");
    if !root.exists() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let Ok(projects) = fs::read_dir(&root) else {
        return out;
    };
    for proj in projects.flatten() {
        let proj_dir = proj.path();
        if !proj_dir.is_dir() {
            continue;
        }
        let proj_name = proj.file_name().to_string_lossy().into_owned();
        let project_root = fs::read_to_string(proj_dir.join(".project_root"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(proj_name);

        let chats_dir = proj_dir.join("chats");
        let mut found_chat = false;
        if chats_dir.exists() {
            if let Ok(files) = fs::read_dir(&chats_dir) {
                for f in files.flatten() {
                    let file_path = f.path();
                    let fname = f.file_name().to_string_lossy().into_owned();
                    if !file_path.is_file() || !fname.ends_with(".json") {
                        continue;
                    }
                    found_chat = true;
                    let (_, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));
                    let raw = fs::read_to_string(&file_path).unwrap_or_default();
                    let j = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
                    let sid = j
                        .get("sessionId")
                        .and_then(|v| v.as_str())
                        .unwrap_or_else(|| fname.trim_end_matches(".json"))
                        .to_string();
                    let msgs = j.get("messages").and_then(|m| m.as_array());
                    let first_user_text = msgs
                        .and_then(|arr| {
                            arr.iter().find(|m| {
                                m.get("type").and_then(|v| v.as_str()) == Some("user")
                                    || m.get("role").and_then(|v| v.as_str()) == Some("user")
                            })
                        })
                        .map(|m| {
                            extract_text_from_value(
                                m.get("content")
                                    .or_else(|| m.get("message"))
                                    .or_else(|| m.get("parts")),
                            )
                        })
                        .unwrap_or_default();
                    let title = j
                        .get("title")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&first_user_text)
                        .to_string();
                    let ts_ms = to_ms_value(j.get("lastUpdated").or_else(|| j.get("startTime")));
                    let eff_mtime = if ts_ms > 0 { ts_ms } else { mtime_ms };

                    let truth = fold_gemini_session(&j, eff_mtime as i64, now_ms as i64);
                    let sess = enforce_honesty(UnifiedSession {
                        id: format!("gemini:{sid}"),
                        environment_id: cfg.environment_id.clone(),
                        host_label: cfg.host_label.clone(),
                        client: "gemini".to_string(),
                        origin_mode: OriginMode::AttachedExternal,
                        title: truncate_chars(&title, TITLE_CHARS),
                        project_path: project_root.clone(),
                        worktree_path: None,
                        phase: truth.phase,
                        source: SessionSource {
                            kind: truth.source_kind,
                            verified: truth.verified,
                            observed_at: eff_mtime,
                        },
                        unknown: truth.unknown_reason.map(|r| UnknownDetail { reason: r }),
                        last_seq: 0,
                        updated_at: eff_mtime,
                    });
                    out.push(ScannedSession {
                        session: sess,
                        file: Some(file_path.to_string_lossy().into_owned()),
                        reachable: true,
                        reason: "Gemini CLI 会话真值就绪。".to_string(),
                        rule: truth.rule,
                        waiting: truth.waiting,
                        mtime_ms: eff_mtime,
                    });
                }
            }
        }

        if !found_chat {
            let logs_file = proj_dir.join("logs.json");
            if let Some((_, mtime_ms)) = stat_meta(&logs_file) {
                let raw = fs::read_to_string(&logs_file).unwrap_or_default();
                if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) {
                    let mut by_id: HashMap<String, (String, u64)> = HashMap::new();
                    for item in arr {
                        let Some(sid) = item.get("sessionId").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let ts = to_ms_value(item.get("timestamp")).max(mtime_ms);
                        let msg = if item.get("type").and_then(|v| v.as_str()) == Some("user") {
                            item.get("message")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string()
                        } else {
                            String::new()
                        };
                        let entry = by_id
                            .entry(sid.to_string())
                            .or_insert_with(|| (String::new(), ts));
                        if ts > entry.1 {
                            entry.1 = ts;
                        }
                        if entry.0.is_empty() && !msg.is_empty() {
                            entry.0 = msg;
                        }
                    }
                    for (sid, (title, ts)) in by_id {
                        out.push(make_mtime_session(
                            cfg,
                            "gemini",
                            &sid,
                            &logs_file,
                            &title,
                            &project_root,
                            ts,
                            "Gemini CLI logs.json（只读 mtime）。",
                        ));
                    }
                }
            }
        }
    }
    out
}

fn scan_qwen(cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
    let root = cfg.home_dir.join(".qwen").join("projects");
    if !root.exists() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let Ok(projs) = fs::read_dir(&root) else {
        return out;
    };
    for proj in projs.flatten() {
        let proj_dir = proj.path();
        if !proj_dir.is_dir() {
            continue;
        }
        let proj_name = proj.file_name().to_string_lossy().into_owned();
        let chats_dir = proj_dir.join("chats");
        let target_dir = if chats_dir.exists() { chats_dir } else { proj_dir };
        let Ok(files) = fs::read_dir(&target_dir) else {
            continue;
        };
        for f in files.flatten() {
            let file_path = f.path();
            let fname = f.file_name().to_string_lossy().into_owned();
            if !file_path.is_file() || !fname.ends_with(".jsonl") {
                continue;
            }
            let (_, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));
            let id = fname.trim_end_matches(".jsonl");
            let head = read_head_text(&file_path, HEAD_BYTES);
            let mut title = String::new();
            let mut cwd = String::new();
            for j in parse_head_lines(&head, 60) {
                if cwd.is_empty() {
                    if let Some(c) = j.get("cwd").and_then(|v| v.as_str()) {
                        cwd = c.to_string();
                    }
                }
                if title.is_empty()
                    && (j.get("type").and_then(|v| v.as_str()) == Some("user")
                        || j.pointer("/message/role").and_then(|v| v.as_str()) == Some("user"))
                {
                    title = extract_text_from_value(
                        j.pointer("/message/parts")
                            .or_else(|| j.pointer("/message/content"))
                            .or_else(|| j.get("content")),
                    );
                }
                if !title.is_empty() && !cwd.is_empty() {
                    break;
                }
            }
            let truth = fold_qwen_transcript(&file_path, now_ms as i64, mtime_ms as i64);
            let sess = enforce_honesty(UnifiedSession {
                id: format!("qwen:{id}"),
                environment_id: cfg.environment_id.clone(),
                host_label: cfg.host_label.clone(),
                client: "qwen".to_string(),
                origin_mode: OriginMode::AttachedExternal,
                title: truncate_chars(&title, TITLE_CHARS),
                project_path: if cwd.is_empty() { proj_name.clone() } else { cwd },
                worktree_path: None,
                phase: truth.phase,
                source: SessionSource {
                    kind: truth.source_kind,
                    verified: truth.verified,
                    observed_at: mtime_ms,
                },
                unknown: truth.unknown_reason.map(|r| UnknownDetail { reason: r }),
                last_seq: 0,
                updated_at: mtime_ms,
            });
            out.push(ScannedSession {
                session: sess,
                file: Some(file_path.to_string_lossy().into_owned()),
                reachable: true,
                reason: "Qwen Code 会话真值就绪。".to_string(),
                rule: truth.rule,
                waiting: truth.waiting,
                mtime_ms,
            });
        }
    }
    out
}

fn scan_buddy_family(cfg: &ScanConfig) -> Vec<ScannedSession> {
    let variants = [
        ("codebuddy", cfg.home_dir.join(".codebuddy").join("projects")),
        ("workbuddy", cfg.home_dir.join(".workbuddy").join("projects")),
        ("workbuddy-ai", cfg.home_dir.join(".workbuddy-ai").join("projects")),
    ];
    let mut out = Vec::new();
    for (client, dir) in variants {
        if !dir.exists() {
            continue;
        }
        let Ok(projs) = fs::read_dir(&dir) else {
            continue;
        };
        for proj in projs.flatten() {
            let proj_dir = proj.path();
            if !proj_dir.is_dir() {
                continue;
            }
            let proj_name = proj.file_name().to_string_lossy().into_owned();
            let Ok(files) = fs::read_dir(&proj_dir) else {
                continue;
            };
            for f in files.flatten() {
                let file_path = f.path();
                let fname = f.file_name().to_string_lossy().into_owned();
                if !file_path.is_file() || !fname.ends_with(".jsonl") {
                    continue;
                }
                let (_, mtime_ms) = stat_meta(&file_path).unwrap_or((0, 0));
                let id = fname.trim_end_matches(".jsonl");
                let mut title = String::new();
                let mut cwd = String::new();
                let meta_file = proj_dir.join(format!("{id}.meta.json"));
                if let Ok(raw) = fs::read_to_string(&meta_file) {
                    if let Ok(mj) = serde_json::from_str::<Value>(&raw) {
                        title = mj
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        cwd = mj
                            .get("cwd")
                            .or_else(|| mj.get("workspacePath"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                    }
                }
                if title.is_empty() || cwd.is_empty() {
                    let head = read_head_text(&file_path, HEAD_BYTES);
                    for j in parse_head_lines(&head, 50) {
                        if cwd.is_empty() {
                            if let Some(c) = j.get("cwd").and_then(|v| v.as_str()) {
                                cwd = c.to_string();
                            }
                        }
                        if title.is_empty()
                            && (j.get("role").and_then(|v| v.as_str()) == Some("user")
                                || j.get("type").and_then(|v| v.as_str()) == Some("user")
                                || j.pointer("/message/role").and_then(|v| v.as_str())
                                    == Some("user"))
                        {
                            title = extract_text_from_value(
                                j.get("content").or_else(|| j.pointer("/message/content")),
                            );
                        }
                        if !title.is_empty() && !cwd.is_empty() {
                            break;
                        }
                    }
                }
                out.push(make_mtime_session(
                    cfg,
                    client,
                    id,
                    &file_path,
                    &title,
                    if cwd.is_empty() { &proj_name } else { &cwd },
                    mtime_ms,
                    "仅依据转录 mtime 监控。",
                ));
            }
        }
    }
    out
}

fn walk_jsonl_bounded(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<(PathBuf, u64)>) {
    if depth > max_depth || out.len() >= 60 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "subagents" || name == "node_modules" {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            walk_jsonl_bounded(&p, depth + 1, max_depth, out);
        } else if p.is_file() && name.ends_with(".jsonl") {
            if let Some((_, m)) = stat_meta(&p) {
                out.push((p, m));
            }
        }
    }
}

fn scan_generic_jsonl_client(
    cfg: &ScanConfig,
    client: &str,
    roots: Vec<PathBuf>,
) -> Vec<ScannedSession> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        let mut files = Vec::new();
        walk_jsonl_bounded(&root, 0, 3, &mut files);
        files.sort_by(|a, b| b.1.cmp(&a.1));
        for (file_path, mtime_ms) in files.into_iter().take(30) {
            let fname = file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let parent = file_path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let id = if matches!(fname.as_str(), "events" | "context" | "transcript") {
                parent.clone()
            } else {
                fname
            };
            if id.is_empty() || !seen_ids.insert(id.clone()) {
                continue;
            }
            let head = read_head_text(&file_path, HEAD_BYTES);
            let mut title = String::new();
            let mut cwd = String::new();
            for j in parse_head_lines(&head, 50) {
                if cwd.is_empty() {
                    if let Some(c) = j
                        .get("cwd")
                        .or_else(|| j.get("workingDirectory"))
                        .or_else(|| j.get("workspace"))
                        .or_else(|| j.pointer("/payload/cwd"))
                        .and_then(|v| v.as_str())
                    {
                        cwd = c.to_string();
                    }
                }
                if title.is_empty() {
                    if let Some(t) = j.get("title").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
                    {
                        title = t.to_string();
                    } else if j.get("type").and_then(|v| v.as_str()) == Some("user")
                        || j.get("role").and_then(|v| v.as_str()) == Some("user")
                        || j.pointer("/message/role").and_then(|v| v.as_str()) == Some("user")
                    {
                        title = extract_text_from_value(
                            j.pointer("/message/content")
                                .or_else(|| j.pointer("/message/parts"))
                                .or_else(|| j.get("content"))
                                .or_else(|| j.get("text"))
                                .or_else(|| j.get("prompt")),
                        );
                    }
                }
                if !title.is_empty() && !cwd.is_empty() {
                    break;
                }
            }
            let proj = if !cwd.is_empty() {
                cwd
            } else if parent != "sessions" && parent != "projects" {
                parent
            } else {
                String::new()
            };
            out.push(make_mtime_session(
                cfg,
                client,
                &id,
                &file_path,
                &title,
                &proj,
                mtime_ms,
                "仅依据转录 mtime 监控。",
            ));
        }
    }
    out
}

fn scan_cline_and_roo(cfg: &ScanConfig) -> Vec<ScannedSession> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    // Cline 4: ~/.cline/data/sessions/<id>/<id>.json
    let v4_root = cfg.home_dir.join(".cline").join("data").join("sessions");
    if let Ok(entries) = fs::read_dir(&v4_root) {
        for e in entries.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            let id = e.file_name().to_string_lossy().into_owned();
            let manifest = dir.join(format!("{id}.json"));
            let Some((_, mtime_ms)) = stat_meta(&manifest) else {
                continue;
            };
            let raw = fs::read_to_string(&manifest).unwrap_or_default();
            let j = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
            let title = j
                .get("title")
                .or_else(|| j.get("task"))
                .or_else(|| j.get("prompt"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let cwd = j
                .get("cwd")
                .or_else(|| j.get("workspacePath"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let eff_ms = to_ms_value(j.get("updatedAt").or_else(|| j.get("createdAt"))).max(mtime_ms);
            seen.insert(format!("cline:{id}"));
            out.push(make_mtime_session(
                cfg,
                "cline",
                &id,
                &manifest,
                title,
                cwd,
                eff_ms,
                "Cline v4 会话（只读 mtime）。",
            ));
        }
    }

    // Cline v3 / Roo Code ui_messages.json across standard editor globalStorage
    let editors = ["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf", "Antigravity"];
    let mut roots: Vec<(&str, PathBuf)> = vec![(
        "cline",
        cfg.home_dir.join(".cline").join("data").join("tasks"),
    )];
    for ed in editors {
        for (client, ext) in [
            ("cline", "saoudrizwan.claude-dev"),
            ("roo", "rooveterinaryinc.roo-cline"),
        ] {
            roots.push((
                client,
                cfg.home_dir
                    .join("AppData")
                    .join("Roaming")
                    .join(ed)
                    .join("User")
                    .join("globalStorage")
                    .join(ext)
                    .join("tasks"),
            ));
            roots.push((
                client,
                cfg.home_dir
                    .join("Library")
                    .join("Application Support")
                    .join(ed)
                    .join("User")
                    .join("globalStorage")
                    .join(ext)
                    .join("tasks"),
            ));
            roots.push((
                client,
                cfg.home_dir
                    .join(".config")
                    .join(ed)
                    .join("User")
                    .join("globalStorage")
                    .join(ext)
                    .join("tasks"),
            ));
        }
    }

    for (client, root) in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for e in entries.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            let id = e.file_name().to_string_lossy().into_owned();
            let key = format!("{client}:{id}");
            if !seen.insert(key) {
                continue;
            }
            let ui_file = dir.join("ui_messages.json");
            let Some((_, mtime_ms)) = stat_meta(&ui_file) else {
                continue;
            };
            let title = fs::read_to_string(&ui_file)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| {
                    v.as_array().and_then(|arr| {
                        arr.iter()
                            .find_map(|m| m.get("text").and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()))
                            .map(ToString::to_string)
                    })
                })
                .unwrap_or_default();
            out.push(make_mtime_session(
                cfg,
                client,
                &id,
                &ui_file,
                &title,
                "",
                mtime_ms,
                "VS Code 扩展任务（只读 mtime）。",
            ));
        }
    }

    out
}

fn scan_cursor(cfg: &ScanConfig) -> Vec<ScannedSession> {
    let mut out = Vec::new();
    let chats = cfg.home_dir.join(".cursor").join("chats");
    if let Ok(entries) = fs::read_dir(&chats) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let id = e.file_name().to_string_lossy().into_owned();
            let (_, mtime_ms) = stat_meta(&p).unwrap_or((0, 0));
            out.push(make_mtime_session(
                cfg,
                "cursor",
                &id,
                &p,
                &id,
                "",
                mtime_ms,
                "Cursor 会话目录（只读 mtime）。",
            ));
        }
    }
    let proj_sessions = scan_generic_jsonl_client(
        cfg,
        "cursor",
        vec![cfg.home_dir.join(".cursor").join("projects")],
    );
    out.extend(proj_sessions);
    out
}

fn scan_sqlite_family(cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
    struct SqliteSpec {
        client: &'static str,
        paths: Vec<PathBuf>,
        table: &'static str,
        has_msg_truth: bool,
    }

    let specs = vec![
        SqliteSpec {
            client: "mimocode",
            paths: vec![cfg
                .home_dir
                .join(".local")
                .join("share")
                .join("mimocode")
                .join("mimocode.db")],
            table: "session",
            has_msg_truth: true,
        },
        SqliteSpec {
            client: "kilo",
            paths: vec![cfg
                .home_dir
                .join(".local")
                .join("share")
                .join("kilo")
                .join("kilo.db")],
            table: "session",
            has_msg_truth: false,
        },
        SqliteSpec {
            client: "zcode",
            paths: vec![cfg
                .home_dir
                .join(".zcode")
                .join("cli")
                .join("db")
                .join("db.sqlite")],
            table: "session",
            has_msg_truth: false,
        },
        SqliteSpec {
            client: "goose",
            paths: vec![
                cfg.home_dir
                    .join(".local")
                    .join("share")
                    .join("goose")
                    .join("sessions")
                    .join("sessions.db"),
                cfg.home_dir
                    .join("AppData")
                    .join("Roaming")
                    .join("Block")
                    .join("goose")
                    .join("data")
                    .join("sessions")
                    .join("sessions.db"),
            ],
            table: "sessions",
            has_msg_truth: false,
        },
        SqliteSpec {
            client: "hermes",
            paths: vec![cfg.home_dir.join(".hermes").join("state.db")],
            table: "sessions",
            has_msg_truth: false,
        },
        SqliteSpec {
            client: "devin",
            paths: vec![cfg
                .home_dir
                .join(".local")
                .join("share")
                .join("devin")
                .join("cli")
                .join("sessions.db")],
            table: "sessions",
            has_msg_truth: false,
        },
    ];

    let mut out = Vec::new();
    for spec in specs {
        let Some(db_path) = spec.paths.into_iter().find(|p| p.exists()) else {
            continue;
        };
        let (_, mtime_ms) = stat_meta(&db_path).unwrap_or((0, 0));
        let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        else {
            continue;
        };
        let cols: Vec<String> = conn
            .prepare(&format!("PRAGMA table_info({})", spec.table))
            .ok()
            .and_then(|mut st| {
                st.query_map([], |r| r.get::<_, String>(1))
                    .ok()
                    .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        if cols.is_empty() {
            continue;
        }
        let col_set: HashSet<&str> = cols.iter().map(String::as_str).collect();
        let id_col = if col_set.contains("id") {
            "id"
        } else if col_set.contains("session_id") {
            "session_id"
        } else {
            continue;
        };
        let title_col = ["title", "description", "name"]
            .into_iter()
            .find(|c| col_set.contains(c));
        let dir_col = ["directory", "working_dir", "cwd", "path"]
            .into_iter()
            .find(|c| col_set.contains(c));
        let updated_col = [
            "time_updated",
            "updated_at",
            "last_active_at",
            "started_at",
            "time_created",
            "created_at",
        ]
        .into_iter()
        .find(|c| col_set.contains(c));

        let mut wheres = Vec::new();
        if col_set.contains("parent_id") {
            wheres.push("parent_id IS NULL");
        }
        if col_set.contains("time_archived") {
            wheres.push("time_archived IS NULL");
        }
        if col_set.contains("time_deleted") {
            wheres.push("time_deleted IS NULL");
        }
        let where_sql = if wheres.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", wheres.join(" AND "))
        };
        let order_sql = updated_col
            .map(|c| format!("ORDER BY {c} DESC"))
            .unwrap_or_default();
        let sel = format!(
            "{id_col} AS id, {} AS title, {} AS dir, COALESCE({}, 0) AS updated",
            title_col.unwrap_or("''"),
            dir_col.unwrap_or("''"),
            updated_col.unwrap_or("0")
        );

        let has_msg_table = spec.has_msg_truth
            && conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='message'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;

        let Ok(mut stmt) = conn.prepare(&format!(
            "SELECT {sel} FROM {} {where_sql} {order_sql} LIMIT 25",
            spec.table
        )) else {
            continue;
        };
        let Ok(rows) = stmt.query_map([], |r| {
            let sid: String = r.get(0)?;
            let title: String = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            let dir: String = r.get::<_, Option<String>>(2)?.unwrap_or_default();
            let upd: i64 = r.get::<_, Option<i64>>(3)?.unwrap_or(0);
            Ok((sid, title, dir, upd))
        }) else {
            continue;
        };

        for row in rows.flatten() {
            let (sid, title, dir, upd) = row;
            let row_ms = if upd > 0 {
                (if upd < 100_000_000_000 { upd * 1000 } else { upd }) as u64
            } else {
                mtime_ms
            };
            if has_msg_table {
                let truth =
                    fold_opencode_db_truth(&conn, &sid, now_ms as i64, row_ms as i64);
                let sess = enforce_honesty(UnifiedSession {
                    id: format!("{}:{sid}", spec.client),
                    environment_id: cfg.environment_id.clone(),
                    host_label: cfg.host_label.clone(),
                    client: spec.client.to_string(),
                    origin_mode: OriginMode::AttachedExternal,
                    title: truncate_chars(&title, TITLE_CHARS),
                    project_path: dir,
                    worktree_path: None,
                    phase: truth.phase,
                    source: SessionSource {
                        kind: truth.source_kind,
                        verified: truth.verified,
                        observed_at: if truth.last_ms > 0 {
                            truth.last_ms as u64
                        } else {
                            row_ms
                        },
                    },
                    unknown: truth.unknown_reason.map(|r| UnknownDetail { reason: r }),
                    last_seq: 0,
                    updated_at: row_ms,
                });
                out.push(ScannedSession {
                    session: sess,
                    file: Some(db_path.to_string_lossy().into_owned()),
                    reachable: true,
                    reason: format!("{} CLI 会话就绪。", spec.client),
                    rule: truth.rule,
                    waiting: None,
                    mtime_ms: row_ms,
                });
            } else {
                out.push(make_mtime_session(
                    cfg,
                    spec.client,
                    &sid,
                    &db_path,
                    &title,
                    &dir,
                    row_ms,
                    "SQLite 会话表（只读 mtime）。",
                ));
            }
        }
    }
    out
}

/// Scans the remaining 22 local coding agents beyond the 5 flagship clients.
pub fn scan_extra_clients(cfg: &ScanConfig, now_ms: u64) -> Vec<ScannedSession> {
    let mut out = Vec::new();
    out.extend(scan_gemini(cfg, now_ms));
    out.extend(scan_qwen(cfg, now_ms));
    out.extend(scan_buddy_family(cfg));
    out.extend(scan_cline_and_roo(cfg));
    out.extend(scan_cursor(cfg));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "qoder",
        vec![
            cfg.home_dir.join(".qoder").join("projects"),
            cfg.home_dir
                .join("AppData")
                .join("Roaming")
                .join("Qoder")
                .join("SharedClientCache")
                .join("cli")
                .join("projects"),
            cfg.home_dir
                .join("Library")
                .join("Application Support")
                .join("Qoder")
                .join("SharedClientCache")
                .join("cli")
                .join("projects"),
        ],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "qoder-cn",
        vec![cfg.home_dir.join(".qoder-cn").join("projects")],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "kimi",
        vec![
            cfg.home_dir.join(".kimi").join("sessions"),
            cfg.home_dir.join(".kimi-code").join("sessions"),
        ],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "openclaw",
        vec![
            cfg.home_dir.join(".openclaw").join("agents"),
            cfg.home_dir.join(".clawdbot").join("agents"),
        ],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "pi",
        vec![cfg.home_dir.join(".pi").join("agent").join("sessions")],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "omp",
        vec![cfg.home_dir.join(".omp").join("agent").join("sessions")],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "droid",
        vec![cfg.home_dir.join(".factory").join("sessions")],
    ));
    out.extend(scan_generic_jsonl_client(
        cfg,
        "copilot",
        vec![cfg.home_dir.join(".copilot").join("session-state")],
    ));
    out.extend(scan_sqlite_family(cfg, now_ms));

    // Deduplicate by session id, keeping newest mtime
    let mut dedup: HashMap<String, ScannedSession> = HashMap::new();
    for item in out {
        let id = item.session.id.clone();
        match dedup.get(&id) {
            Some(prev) if prev.mtime_ms >= item.mtime_ms => {}
            _ => {
                dedup.insert(id, item);
            }
        }
    }
    dedup.into_values().collect()
}
