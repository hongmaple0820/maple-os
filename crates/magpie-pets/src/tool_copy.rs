use std::collections::HashMap;

pub const COMPLETION_SETTLE_MS: u64 = 1_500;

fn is_sensitive_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    upper == "API_KEY"
        || upper.ends_with("_API_KEY")
        || upper == "APIKEY"
        || upper == "TOKEN"
        || upper.ends_with("_TOKEN")
        || upper == "SECRET"
        || upper.ends_with("_SECRET")
        || upper == "PASSWORD"
        || upper.ends_with("_PASSWORD")
        || upper == "PASSWD"
        || upper == "SESSDATA"
        || upper.ends_with("_SESSDATA")
}

/// Strictly strips `API_KEY=...`, `TOKEN=...`, `SECRET=...`, `PASSWORD=...`, `SESSDATA=...`,
/// `Bearer ...`, and `sk-...` credentials before any display or speech bubble.
pub fn redact_sensitive_args(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        let prev_is_ident = if i == 0 {
            false
        } else {
            let b = bytes[i - 1];
            b.is_ascii_alphanumeric() || b == b'_'
        };

        // 1. `Bearer <token>` (case-insensitive)
        if !prev_is_ident && i + 7 <= len && input[i..].get(..6).is_some_and(|s| s.eq_ignore_ascii_case("bearer")) {
            let after_bearer = bytes[i + 6];
            if after_bearer.is_ascii_whitespace() {
                out.push_str("Bearer ");
                i += 6;
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                while i < len
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'"' | b'\'' | b';' | b',' | b')')
                {
                    i += 1;
                }
                out.push_str("[REDACTED]");
                continue;
            }
        }

        // 2. `sk-<token>`
        if !prev_is_ident && input[i..].starts_with("sk-") && i + 3 < len {
            let next_b = bytes[i + 3];
            if next_b.is_ascii_alphanumeric() || next_b == b'_' || next_b == b'-' {
                i += 3;
                while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-')) {
                    i += 1;
                }
                out.push_str("[REDACTED]");
                continue;
            }
        }

        // 3. `KEY=VALUE` assignments for sensitive keys
        if !prev_is_ident && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            let key_start = i;
            let mut k = i;
            while k < len && (bytes[k].is_ascii_alphanumeric() || matches!(bytes[k], b'_' | b'-' | b'.')) {
                k += 1;
            }
            if k < len && bytes[k] == b'=' {
                let key = &input[key_start..k];
                if is_sensitive_key(key) {
                    out.push_str(key);
                    out.push('=');
                    i = k + 1;
                    if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                        let quote = bytes[i];
                        i += 1;
                        while i < len {
                            if bytes[i] == b'\\' && i + 1 < len {
                                i += 2;
                                continue;
                            }
                            if bytes[i] == quote {
                                i += 1;
                                break;
                            }
                            i += 1;
                        }
                    } else {
                        while i < len
                            && !bytes[i].is_ascii_whitespace()
                            && !matches!(bytes[i], b';' | b'&' | b',' | b'|' | b')' | b'"' | b'\'')
                        {
                            i += 1;
                        }
                    }
                    out.push_str("[REDACTED]");
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}...")
    } else {
        taken
    }
}

fn compact_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

/// Deterministic zero-LLM translator covering 14+ tool/shell verbs, keeping output concise and redacted.
pub fn translate_tool_speech(tool_name: &str, detail: &str, lang: &str) -> String {
    let zh = lang != "en";
    let clean_tool = compact_whitespace(&redact_sensitive_args(tool_name));
    let clean_detail = compact_whitespace(&redact_sensitive_args(detail));
    let tool_lc = clean_tool.to_ascii_lowercase();
    let detail_lc = clean_detail.to_ascii_lowercase();

    let action = if detail_lc.contains("git commit") || tool_lc == "git commit" {
        if zh { "正在提交变更" } else { "Committing changes" }
    } else if detail_lc.contains("git push") || tool_lc == "git push" {
        if zh { "正在推送分支" } else { "Pushing branch" }
    } else if detail_lc.contains("cargo test") || tool_lc == "cargo test" {
        if zh { "正在跑 Rust 测试" } else { "Running Rust tests" }
    } else if contains_any(&detail_lc, &["npm test", "pnpm test", "yarn test", "vitest", "jest", "pytest"])
        || tool_lc == "npm test"
    {
        if zh { "正在跑项目测试" } else { "Running test suite" }
    } else if contains_any(&tool_lc, &["edit", "write", "apply_patch", "replace", "patch"]) {
        if zh { "正在改写文件" } else { "Editing files" }
    } else if contains_any(&tool_lc, &["read", "cat", "view", "head", "tail"])
        || detail_lc.starts_with("cat ")
    {
        if zh { "正在阅读代码" } else { "Reading files" }
    } else if contains_any(&tool_lc, &["grep", "search", "ripgrep", "glob", "find"])
        || detail_lc.starts_with("rg ")
        || detail_lc.starts_with("grep ")
    {
        if zh { "正在检索线索" } else { "Searching codebase" }
    } else if contains_any(&tool_lc, &["build", "compile"])
        || contains_any(&detail_lc, &["cargo build", "npm run build", "vite build", "flutter build"])
    {
        if zh { "正在构建编译" } else { "Building project" }
    } else if contains_any(&tool_lc, &["sql", "sqlite", "postgres", "psql", "mysql"])
        || contains_any(&detail_lc, &["select ", "insert ", "update ", "alter table", "psql ", "sqlite3 "])
    {
        if zh { "正在执行 SQL 查询" } else { "Running SQL query" }
    } else if contains_any(&tool_lc, &["deploy", "release", "publish"])
        || contains_any(&detail_lc, &["deploy", "kubectl apply", "vercel "])
    {
        if zh { "正在执行部署" } else { "Deploying service" }
    } else if contains_any(&tool_lc, &["http", "fetch", "curl", "wget", "web"])
        || contains_any(&detail_lc, &["curl ", "wget ", "http://", "https://"])
    {
        if zh { "正在请求网络" } else { "Fetching remote data" }
    } else if contains_any(&tool_lc, &["approval", "approve", "decide"]) {
        if zh { "正在处理审批" } else { "Handling approval" }
    } else if contains_any(&tool_lc, &["ask", "question"]) {
        if zh { "正在向你请示" } else { "Asking for input" }
    } else if contains_any(&tool_lc, &["bash", "shell", "run_command", "exec", "terminal", "powershell"]) {
        if zh { "正在执行终端命令" } else { "Running shell command" }
    } else {
        let fallback_name = truncate_chars(&clean_tool, 20);
        if clean_detail.is_empty() {
            return if zh {
                format!("正在执行 {fallback_name}")
            } else {
                format!("Running {fallback_name}")
            };
        }
        return if zh {
            format!("正在执行 {fallback_name}: {}", truncate_chars(&clean_detail, 44))
        } else {
            format!("Running {fallback_name}: {}", truncate_chars(&clean_detail, 44))
        };
    };

    if clean_detail.is_empty() {
        action.to_string()
    } else {
        format!("{action}: {}", truncate_chars(&clean_detail, 44))
    }
}

/// Enforces a `1500ms` settle window so completion bubbles/announcements do not fire prematurely
/// while sub-agents or follow-up turns are still spinning up.
#[derive(Debug, Default, Clone)]
pub struct CompletionSettler {
    pending: HashMap<String, u64>,
}

impl CompletionSettler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schedule_completion(&mut self, session_id: &str, at_ms: u64) {
        self.pending.insert(session_id.to_string(), at_ms);
    }

    pub fn cancel_completion(&mut self, session_id: &str) -> bool {
        self.pending.remove(session_id).is_some()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn poll_settled(&mut self, now_ms: u64) -> Vec<String> {
        let mut ready: Vec<String> = self
            .pending
            .iter()
            .filter_map(|(sid, &at_ms)| {
                if now_ms.saturating_sub(at_ms) >= COMPLETION_SETTLE_MS {
                    Some(sid.clone())
                } else {
                    None
                }
            })
            .collect();
        ready.sort();
        for sid in &ready {
            self.pending.remove(sid);
        }
        ready
    }
}

/// Extracts a short file basename (never full local path) from a redacted detail string.
fn short_file_target(detail: &str) -> Option<String> {
    for tok in detail.split_whitespace() {
        let clean = tok.trim_matches(|c| matches!(c, '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '{' | '}'));
        if clean.is_empty() || clean.starts_with('-') || clean.starts_with("http") {
            continue;
        }
        if clean.contains('/') || clean.contains('\\') || clean.contains('.') {
            let base = clean.rsplit(['/', '\\']).next().unwrap_or(clean);
            if !base.is_empty() && base.len() <= 36 {
                return Some(base.to_string());
            }
        }
    }
    None
}

/// Conversational human-friendly tool bubble copy (inspired by `dsh-pet`), strictly secret-redacted.
pub fn format_semantic_tool_bubble(tool_name: &str, detail: &str, lang: &str) -> String {
    let zh = lang != "en";
    let clean_tool = compact_whitespace(&redact_sensitive_args(tool_name));
    let clean_detail = compact_whitespace(&redact_sensitive_args(detail));
    let tool_lc = clean_tool.to_ascii_lowercase();
    let detail_lc = clean_detail.to_ascii_lowercase();
    let file = short_file_target(&clean_detail);

    if detail_lc.contains("git push") {
        return if zh {
            "该推上去了吧，我来咯".to_string()
        } else {
            "Pushing commits up!".to_string()
        };
    }
    if detail_lc.contains("git commit") {
        return if zh {
            "变更收拾利索，提交一下".to_string()
        } else {
            "Committing clean changes".to_string()
        };
    }
    if detail_lc.contains("cargo test") {
        return if zh {
            "跑一下 cargo test 验验货".to_string()
        } else {
            "Running cargo test suite".to_string()
        };
    }
    if contains_any(&detail_lc, &["npm test", "pnpm test", "vitest", "pytest"]) {
        return if zh {
            "跑一遍测试，稳住别慌".to_string()
        } else {
            "Running tests now".to_string()
        };
    }
    if contains_any(&tool_lc, &["read", "cat", "view", "head", "tail"]) {
        return match file {
            Some(f) => {
                if zh {
                    format!("翻翻 {f} 看看嘛")
                } else {
                    format!("Peeking into {f}")
                }
            }
            None => {
                if zh {
                    "翻翻代码看看嘛".to_string()
                } else {
                    "Reading code files".to_string()
                }
            }
        };
    }
    if contains_any(&tool_lc, &["edit", "write", "patch", "replace"]) {
        return match file {
            Some(f) => {
                if zh {
                    format!("{f} 得改改啦")
                } else {
                    format!("Updating {f}")
                }
            }
            None => {
                if zh {
                    "正在动手改代码啦".to_string()
                } else {
                    "Editing workspace files".to_string()
                }
            }
        };
    }
    if contains_any(&tool_lc, &["grep", "search", "ripgrep", "glob", "find"]) {
        let needle = truncate_chars(&clean_detail, 20);
        return if needle.is_empty() {
            if zh {
                "搜搜线索藏哪儿了呢".to_string()
            } else {
                "Searching for clues".to_string()
            }
        } else if zh {
            format!("找找「{needle}」藏哪儿了")
        } else {
            format!("Searching for \"{needle}\"")
        };
    }
    if contains_any(&tool_lc, &["shell", "bash", "exec", "run_command", "terminal"]) {
        let cmd_short = truncate_chars(&clean_detail, 22);
        return if cmd_short.is_empty() {
            if zh {
                "跑条命令试试看".to_string()
            } else {
                "Running a quick command".to_string()
            }
        } else if zh {
            format!("跑一下 {cmd_short} 咯")
        } else {
            format!("Running {cmd_short}")
        };
    }
    if contains_any(&tool_lc, &["computer_use", "gui", "click", "scroll"]) {
        return if zh {
            "后台悄悄帮你点一下".to_string()
        } else {
            "Quietly clicking in background".to_string()
        };
    }

    translate_tool_speech(&clean_tool, &clean_detail, lang)
}

/// 6-tier quota / balance panic descriptor (every 20% + exact 0% empty; `None` if unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaPanicInfo {
    /// `0` (overflowing, 81–100%) .. `5` (penniless, exact 0%)
    pub tier: u8,
    pub code: &'static str,
    pub label: &'static str,
    pub mood_hint: &'static str,
    pub emote_hint: Option<&'static str>,
}

/// Maps remaining quota percent (`0..=100`) into 6 deterministic panic tiers (`dsh-pet` spirit).
/// Returns `None` when remaining percent is unknown so we NEVER fabricate a 0% panic state.
pub fn classify_quota_panic_tier(remaining_pct: Option<u8>, lang: &str) -> Option<QuotaPanicInfo> {
    let pct = remaining_pct?;
    let zh = lang != "en";
    Some(match pct {
        81..=100 => QuotaPanicInfo {
            tier: 0,
            code: "overflowing",
            label: if zh { "钱袋满溢" } else { "Overflowing" },
            mood_hint: "happy",
            emote_hint: Some("sparkle"),
        },
        61..=80 => QuotaPanicInfo {
            tier: 1,
            code: "jingle",
            label: if zh { "金袋叮当" } else { "Plentiful" },
            mood_hint: "idle",
            emote_hint: None,
        },
        41..=60 => QuotaPanicInfo {
            tier: 2,
            code: "steady",
            label: if zh { "钱袋如常" } else { "Steady" },
            mood_hint: "idle",
            emote_hint: None,
        },
        21..=40 => QuotaPanicInfo {
            tier: 3,
            code: "frowning",
            label: if zh { "数金皱眉" } else { "Running Low" },
            mood_hint: "working",
            emote_hint: Some("sweat"),
        },
        1..=20 => QuotaPanicInfo {
            tier: 4,
            code: "nearly-empty",
            label: if zh { "袋空如洗" } else { "Nearly Empty" },
            mood_hint: "waiting",
            emote_hint: Some("sweat"),
        },
        _ => QuotaPanicInfo {
            tier: 5,
            code: "penniless",
            label: if zh { "分文不剩" } else { "Depleted" },
            mood_hint: "waiting",
            emote_hint: Some("alert"),
        },
    })
}
