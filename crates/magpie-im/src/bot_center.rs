use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use magpie_contracts::domain::{AgentPlatformKind, BotAgentBinding, WorkspaceIsolationPolicy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !id.contains("..")
}

fn snippet_of(content: &str, max_chars: usize) -> String {
    let trimmed = content.trim();
    let mut chars = trimmed.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}...")
    } else {
        taken
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotProfile {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub role: String,
    /// Strict 1:1 Agent Platform binding (MVP-2). Legacy `bot.json` without `agent` defaults cleanly.
    #[serde(default)]
    pub agent: BotAgentBinding,
    /// Optional linked Desktop/Mobile Pet actor ID (e.g. "pip", "claude", "codex").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pet_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_def_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_skin: Option<String>,
    #[serde(default)]
    pub auto_memory: bool,
    #[serde(default)]
    pub channels: Vec<String>,
    pub enabled: bool,
    #[serde(default)]
    pub soul_md: String,
    #[serde(default)]
    pub memory_md: String,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRevision {
    pub id: String,
    pub bot_id: String,
    pub timestamp_ms: u64,
    pub file: String,
    pub summary: String,
    pub content_snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_commit_oid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRule {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub schedule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precheck_cmd: Option<String>,
    pub action_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_project_id: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunLog {
    pub id: String,
    pub rule_id: String,
    pub bot_id: String,
    pub status: String,
    pub output: String,
    pub ran_at: u64,
}

/// Converts UTC epoch millis into `(minute, hour, day_of_month, month, day_of_week)` (`dow`: 0=Sunday..=6=Saturday).
fn utc_calendar_fields(now_ms: u64) -> (u32, u32, u32, u32, u32) {
    let total_secs = (now_ms / 1000) as i64;
    let secs_of_day = total_secs.rem_euclid(86_400);
    let days_since_epoch = total_secs.div_euclid(86_400);

    let hour = (secs_of_day / 3_600) as u32;
    let minute = ((secs_of_day % 3_600) / 60) as u32;
    // 1970-01-01 was Thursday (4)
    let dow = (days_since_epoch + 4).rem_euclid(7) as u32;

    // Civil-from-days algorithm (Howard Hinnant)
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;

    (minute, hour, day, month, dow)
}

fn match_cron_field(expr: &str, value: u32, is_dow: bool) -> bool {
    let normalized_val = if is_dow && value == 7 { 0 } else { value };
    for part in expr.split(',') {
        let token = part.trim();
        if token.is_empty() {
            return false;
        }
        let (range_part, step) = match token.split_once('/') {
            Some((lhs, rhs)) => {
                let Ok(s) = rhs.parse::<u32>() else {
                    return false;
                };
                if s == 0 {
                    return false;
                }
                (lhs, Some(s))
            }
            None => (token, None),
        };

        let in_range = if range_part == "*" {
            match step {
                Some(s) => normalized_val % s == 0,
                None => true,
            }
        } else if let Some((start_s, end_s)) = range_part.split_once('-') {
            let (Ok(start), Ok(end)) = (start_s.parse::<u32>(), end_s.parse::<u32>()) else {
                return false;
            };
            if start > end {
                return false;
            }
            let check = |v: u32| {
                v >= start && v <= end && step.is_none_or(|s| (v - start) % s == 0)
            };
            check(normalized_val) || (is_dow && normalized_val == 0 && check(7))
        } else {
            let Ok(exact) = range_part.parse::<u32>() else {
                return false;
            };
            let target = if is_dow && exact == 7 { 0 } else { exact };
            normalized_val == target
        };

        if in_range {
            return true;
        }
    }
    false
}

/// Safe cron expression matcher supporting `@hourly`, `@daily`, `@manual`, `*/N * * * *`, and standard 5-field expressions.
pub fn matches_cron(schedule: &str, now_ms: u64) -> bool {
    let trimmed = schedule.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("@manual") {
        return false;
    }
    let (minute, hour, dom, month, dow) = utc_calendar_fields(now_ms);
    if trimmed.eq_ignore_ascii_case("@hourly") {
        return minute == 0;
    }
    if trimmed.eq_ignore_ascii_case("@daily") {
        return minute == 0 && hour == 0;
    }

    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    match_cron_field(fields[0], minute, false)
        && match_cron_field(fields[1], hour, false)
        && match_cron_field(fields[2], dom, false)
        && match_cron_field(fields[3], month, false)
        && match_cron_field(fields[4], dow, true)
}

fn run_precheck_cmd(cmd: &str) -> Result<bool, String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return Ok(true);
    }

    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("cmd");
        c.args(["/C", trimmed]);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut command = {
        let mut c = Command::new("sh");
        c.args(["-c", trimmed]);
        c
    };

    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("precheck spawn failed: {e}"))?;

    let deadline = Duration::from_secs(3);
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => {
                if start.elapsed() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("precheck command timed out after 3s".to_string());
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("precheck wait failed: {e}")),
        }
    }
}

fn best_effort_git_commit(bot_dir: &Path, message: &str) -> Option<String> {
    if !bot_dir.join(".git").exists() {
        let init = Command::new("git")
            .arg("init")
            .arg("-q")
            .current_dir(bot_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        if !init.success() {
            return None;
        }
    }

    let add = Command::new("git")
        .args(["add", "SOUL.md", "MEMORY.md", "bot.json"])
        .current_dir(bot_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if !add.success() {
        return None;
    }

    let commit = Command::new("git")
        .args([
            "-c",
            "user.name=Magpie Deck",
            "-c",
            "user.email=noreply@magpie.local",
            "commit",
            "-m",
            message,
            "--quiet",
        ])
        .current_dir(bot_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if !commit.success() {
        return None;
    }

    let out = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(bot_dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let oid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if oid.is_empty() {
        None
    } else {
        Some(oid)
    }
}

pub struct BotCenter {
    bots_root: PathBuf,
    bots: Vec<BotProfile>,
    automations: Vec<AutomationRule>,
}

impl BotCenter {
    /// Opens `<deck_home>/bots`, loading existing Bot profiles/automations and seeding
    /// `"magpie-steward"` (`鹊枢值守管家`) when empty.
    pub fn open(deck_home: &Path) -> Result<Self, String> {
        let bots_root = deck_home.join("bots");
        fs::create_dir_all(&bots_root).map_err(|e| format!("failed to create bots dir: {e}"))?;

        let mut center = Self {
            bots_root,
            bots: Vec::new(),
            automations: Vec::new(),
        };
        center.reload()?;

        if center.bots.is_empty() {
            let ts = now_ms();
            let steward = BotProfile {
                id: "magpie-steward".to_string(),
                name: "鹊枢值守管家".to_string(),
                aliases: vec!["管家".to_string(), "steward".to_string()],
                role: "steward".to_string(),
                agent: BotAgentBinding {
                    platform: AgentPlatformKind::OpenAiCompat,
                    isolation: WorkspaceIsolationPolicy::BotHomeSandbox,
                    ..Default::default()
                },
                pet_id: Some("pip".to_string()),
                default_project_id: None,
                default_agent_def_id: None,
                provider_id: None,
                model: None,
                reasoning_effort: None,
                avatar_skin: Some("cyber".to_string()),
                auto_memory: true,
                channels: vec!["wecom".to_string(), "qq-official".to_string()],
                enabled: true,
                soul_md: "# 鹊枢值守管家 · SOUL\n\n严格遵守真值诚实性与双零干涉原则，高危指令仅拦截不代批。".to_string(),
                memory_md: "# 鹊枢值守管家 · MEMORY\n\n- 初始就绪：等待绑定项目与巡检规则。".to_string(),
                created_at: ts,
                updated_at: ts,
            };
            center.save_bot(steward)?;
        }

        Ok(center)
    }

    fn bot_dir(&self, id: &str) -> PathBuf {
        self.bots_root.join(id)
    }

    fn automations_path(&self) -> PathBuf {
        self.bots_root.join("automations.json")
    }

    fn runs_log_path(&self) -> PathBuf {
        self.bots_root.join("automation_runs.jsonl")
    }

    fn reload(&mut self) -> Result<(), String> {
        let mut loaded_bots = Vec::new();
        let entries =
            fs::read_dir(&self.bots_root).map_err(|e| format!("read bots dir failed: {e}"))?;
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let meta_path = dir.join("bot.json");
            if !meta_path.is_file() {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&meta_path) {
                if let Ok(mut bot) = serde_json::from_str::<BotProfile>(&raw) {
                    if let Ok(soul) = fs::read_to_string(dir.join("SOUL.md")) {
                        bot.soul_md = soul;
                    }
                    if let Ok(mem) = fs::read_to_string(dir.join("MEMORY.md")) {
                        bot.memory_md = mem;
                    }
                    loaded_bots.push(bot);
                }
            }
        }
        loaded_bots.sort_by(|a, b| a.id.cmp(&b.id));
        self.bots = loaded_bots;

        let auto_path = self.automations_path();
        if auto_path.is_file() {
            let raw = fs::read_to_string(&auto_path)
                .map_err(|e| format!("read automations failed: {e}"))?;
            self.automations = serde_json::from_str(&raw).unwrap_or_default();
        } else {
            self.automations.clear();
        }

        Ok(())
    }

    fn persist_automations(&self) -> Result<(), String> {
        let body = serde_json::to_string_pretty(&self.automations)
            .map_err(|e| format!("serialize automations failed: {e}"))?;
        fs::write(self.automations_path(), body)
            .map_err(|e| format!("write automations failed: {e}"))
    }

    fn append_run_log(&self, log: &AutomationRunLog) -> Result<(), String> {
        let line = serde_json::to_string(log)
            .map_err(|e| format!("serialize run log failed: {e}"))?;
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.runs_log_path())
            .map_err(|e| format!("open run log failed: {e}"))?;
        writeln!(f, "{line}").map_err(|e| format!("write run log failed: {e}"))
    }

    pub fn list_bots(&self) -> Vec<BotProfile> {
        self.bots.clone()
    }

    pub fn get_bot(&self, id: &str) -> Option<BotProfile> {
        self.bots.iter().find(|b| b.id == id).cloned()
    }

    pub fn save_bot(&mut self, mut bot: BotProfile) -> Result<BotProfile, String> {
        if !is_safe_id(&bot.id) {
            return Err(format!("invalid bot id `{}`", bot.id));
        }
        // Validate strict 1:1 Agent Platform binding and keep legacy fields synchronized
        bot.agent.validate()?;
        if bot.agent.provider_id.is_none() && bot.provider_id.is_some() {
            bot.agent.provider_id = bot.provider_id.clone();
        } else if bot.provider_id.is_none() && bot.agent.provider_id.is_some() {
            bot.provider_id = bot.agent.provider_id.clone();
        }
        if bot.agent.default_model.is_none() && bot.model.is_some() {
            bot.agent.default_model = bot.model.clone();
        } else if bot.model.is_none() && bot.agent.default_model.is_some() {
            bot.model = bot.agent.default_model.clone();
        }
        if bot.agent.reasoning_effort.is_none() && bot.reasoning_effort.is_some() {
            bot.agent.reasoning_effort = bot.reasoning_effort.clone();
        } else if bot.reasoning_effort.is_none() && bot.agent.reasoning_effort.is_some() {
            bot.reasoning_effort = bot.agent.reasoning_effort.clone();
        }
        // Normalize & deduplicate @aliases (disallow control chars and leading `@`)
        let mut clean_aliases = Vec::new();
        for a in bot.aliases {
            let trimmed = a.trim().trim_start_matches('@').trim();
            if trimmed.is_empty()
                || trimmed.len() > 40
                || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                continue;
            }
            if !clean_aliases
                .iter()
                .any(|x: &String| x.eq_ignore_ascii_case(trimmed))
            {
                clean_aliases.push(trimmed.to_string());
            }
        }
        bot.aliases = clean_aliases;
        let ts = now_ms();
        if bot.created_at == 0 {
            bot.created_at = ts;
        }
        bot.updated_at = ts;

        let dir = self.bot_dir(&bot.id);
        fs::create_dir_all(&dir).map_err(|e| format!("create bot dir failed: {e}"))?;

        let prev_soul = fs::read_to_string(dir.join("SOUL.md")).ok();
        let prev_mem = fs::read_to_string(dir.join("MEMORY.md")).ok();
        let soul_changed = match &prev_soul {
            Some(old) => old != &bot.soul_md,
            None => !bot.soul_md.is_empty(),
        };
        let mem_changed = match &prev_mem {
            Some(old) => old != &bot.memory_md,
            None => !bot.memory_md.is_empty(),
        };

        fs::write(dir.join("SOUL.md"), &bot.soul_md)
            .map_err(|e| format!("write SOUL.md failed: {e}"))?;
        fs::write(dir.join("MEMORY.md"), &bot.memory_md)
            .map_err(|e| format!("write MEMORY.md failed: {e}"))?;
        let meta_json = serde_json::to_string_pretty(&bot)
            .map_err(|e| format!("serialize bot.json failed: {e}"))?;
        fs::write(dir.join("bot.json"), meta_json)
            .map_err(|e| format!("write bot.json failed: {e}"))?;

        if soul_changed || mem_changed {
            let mut changed_files = Vec::new();
            if soul_changed {
                changed_files.push("SOUL.md");
            }
            if mem_changed {
                changed_files.push("MEMORY.md");
            }
            let commit_msg = format!("bot({}): update {}", bot.id, changed_files.join(", "));
            let oid = best_effort_git_commit(&dir, &commit_msg);

            let history_path = dir.join("memory_history.jsonl");
            let mut hist_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&history_path)
                .map_err(|e| format!("open memory_history.jsonl failed: {e}"))?;

            if soul_changed {
                let rev = MemoryRevision {
                    id: format!("rev_{}", Uuid::new_v4().simple()),
                    bot_id: bot.id.clone(),
                    timestamp_ms: ts,
                    file: "SOUL.md".to_string(),
                    summary: if prev_soul.is_none() {
                        "Initialized SOUL.md".to_string()
                    } else {
                        "Updated SOUL.md".to_string()
                    },
                    content_snippet: snippet_of(&bot.soul_md, 160),
                    git_commit_oid: oid.clone(),
                };
                let line = serde_json::to_string(&rev)
                    .map_err(|e| format!("serialize revision failed: {e}"))?;
                writeln!(hist_file, "{line}")
                    .map_err(|e| format!("write revision failed: {e}"))?;
            }
            if mem_changed {
                let rev = MemoryRevision {
                    id: format!("rev_{}", Uuid::new_v4().simple()),
                    bot_id: bot.id.clone(),
                    timestamp_ms: ts,
                    file: "MEMORY.md".to_string(),
                    summary: if prev_mem.is_none() {
                        "Initialized MEMORY.md".to_string()
                    } else {
                        "Updated MEMORY.md".to_string()
                    },
                    content_snippet: snippet_of(&bot.memory_md, 160),
                    git_commit_oid: oid,
                };
                let line = serde_json::to_string(&rev)
                    .map_err(|e| format!("serialize revision failed: {e}"))?;
                writeln!(hist_file, "{line}")
                    .map_err(|e| format!("write revision failed: {e}"))?;
            }
        }

        if let Some(pos) = self.bots.iter().position(|b| b.id == bot.id) {
            self.bots[pos] = bot.clone();
        } else {
            self.bots.push(bot.clone());
            self.bots.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Ok(bot)
    }

    pub fn append_memory(&mut self, bot_id: &str, note: &str) -> Result<BotProfile, String> {
        let trimmed = note.trim();
        if trimmed.is_empty() {
            return Err("memory note must not be empty".to_string());
        }
        let mut bot = self
            .get_bot(bot_id)
            .ok_or_else(|| format!("bot `{bot_id}` not found"))?;
        let bullet = if trimmed.starts_with("- ") {
            trimmed.to_string()
        } else {
            format!("- {trimmed}")
        };
        let last_nonempty = bot
            .memory_md
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(str::trim);
        if last_nonempty == Some(bullet.as_str()) {
            return Ok(bot);
        }
        if !bot.memory_md.is_empty() && !bot.memory_md.ends_with('\n') {
            bot.memory_md.push('\n');
        }
        bot.memory_md.push_str(&bullet);
        bot.memory_md.push('\n');
        self.save_bot(bot)
    }

    pub fn delete_bot(&mut self, id: &str) -> Result<bool, String> {
        if !is_safe_id(id) {
            return Err(format!("invalid bot id `{id}`"));
        }
        let existed = self.bots.iter().any(|b| b.id == id);
        self.bots.retain(|b| b.id != id);
        let dir = self.bot_dir(id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| format!("remove bot dir failed: {e}"))?;
        }
        Ok(existed)
    }

    pub fn list_memory_history(&self, bot_id: &str) -> Vec<MemoryRevision> {
        if !is_safe_id(bot_id) {
            return Vec::new();
        }
        let path = self.bot_dir(bot_id).join("memory_history.jsonl");
        let Ok(raw) = fs::read_to_string(path) else {
            return Vec::new();
        };
        raw.lines()
            .filter_map(|line| serde_json::from_str::<MemoryRevision>(line).ok())
            .collect()
    }

    pub fn list_automations(&self) -> Vec<AutomationRule> {
        self.automations.clone()
    }

    pub fn save_automation(&mut self, rule: AutomationRule) -> Result<AutomationRule, String> {
        if !is_safe_id(&rule.id) {
            return Err(format!("invalid automation rule id `{}`", rule.id));
        }
        if !is_safe_id(&rule.bot_id) {
            return Err(format!("invalid bot id `{}`", rule.bot_id));
        }
        if let Some(pos) = self.automations.iter().position(|r| r.id == rule.id) {
            self.automations[pos] = rule.clone();
        } else {
            self.automations.push(rule.clone());
            self.automations.sort_by(|a, b| a.id.cmp(&b.id));
        }
        self.persist_automations()?;
        Ok(rule)
    }

    pub fn delete_automation(&mut self, rule_id: &str) -> Result<bool, String> {
        let before = self.automations.len();
        self.automations.retain(|r| r.id != rule_id);
        let removed = self.automations.len() != before;
        if removed {
            self.persist_automations()?;
        }
        Ok(removed)
    }

    pub fn list_automation_runs(&self, rule_id: Option<&str>) -> Vec<AutomationRunLog> {
        let Ok(raw) = fs::read_to_string(self.runs_log_path()) else {
            return Vec::new();
        };
        raw.lines()
            .filter_map(|line| serde_json::from_str::<AutomationRunLog>(line).ok())
            .filter(|log| rule_id.is_none_or(|rid| log.rule_id == rid))
            .collect()
    }

    fn execute_rule_at(&mut self, rule_idx: usize, ran_at: u64) -> AutomationRunLog {
        let rule = self.automations[rule_idx].clone();
        let (status, output) = if let Some(cmd) = rule.precheck_cmd.as_deref().filter(|s| !s.trim().is_empty()) {
            match run_precheck_cmd(cmd) {
                Ok(true) => self.run_deterministic_action(&rule),
                Ok(false) => (
                    "skipped_precheck".to_string(),
                    "precheck exited non-zero; skipped without invoking agent".to_string(),
                ),
                Err(e) => ("error".to_string(), e),
            }
        } else {
            self.run_deterministic_action(&rule)
        };

        let log = AutomationRunLog {
            id: format!("run_{}", Uuid::new_v4().simple()),
            rule_id: rule.id.clone(),
            bot_id: rule.bot_id.clone(),
            status: status.clone(),
            output: output.clone(),
            ran_at,
        };

        self.automations[rule_idx].last_run_at = Some(ran_at);
        self.automations[rule_idx].last_status = Some(status);
        self.automations[rule_idx].last_output = Some(output);
        let _ = self.persist_automations();
        let _ = self.append_run_log(&log);
        log
    }

    fn run_deterministic_action(&self, rule: &AutomationRule) -> (String, String) {
        let bot = self.get_bot(&rule.bot_id);
        match rule.action_kind.as_str() {
            "look_around_readonly" => {
                let mem_lines = bot.as_ref().map(|b| b.memory_md.lines().count()).unwrap_or(0);
                (
                    "ok".to_string(),
                    format!("readonly check complete for `{}` ({mem_lines} memory lines)", rule.bot_id),
                )
            }
            "memory_consolidate" => {
                let rev_count = self.list_memory_history(&rule.bot_id).len();
                (
                    "ok".to_string(),
                    format!("memory audit complete for `{}` ({rev_count} recorded revisions)", rule.bot_id),
                )
            }
            "notify_digest" => {
                let ch_count = bot.as_ref().map(|b| b.channels.len()).unwrap_or(0);
                (
                    "ok".to_string(),
                    format!("digest prepared for `{}` across {ch_count} channels", rule.bot_id),
                )
            }
            "dispatch_task" => {
                let project = rule
                    .target_project_id
                    .as_deref()
                    .or_else(|| bot.as_ref().and_then(|b| b.default_project_id.as_deref()))
                    .unwrap_or("default");
                (
                    "ok".to_string(),
                    format!("queued dispatch for `{}` -> project `{project}`", rule.bot_id),
                )
            }
            other => (
                "error".to_string(),
                format!("unsupported actionKind `{other}`"),
            ),
        }
    }

    pub fn run_automation_now(&mut self, rule_id: &str) -> Result<AutomationRunLog, String> {
        let idx = self
            .automations
            .iter()
            .position(|r| r.id == rule_id)
            .ok_or_else(|| format!("automation rule `{rule_id}` not found"))?;
        Ok(self.execute_rule_at(idx, now_ms()))
    }

    pub fn tick_due_automations(&mut self, now_ms: u64) -> Vec<AutomationRunLog> {
        let current_minute = now_ms / 60_000;
        let due_indices: Vec<usize> = self
            .automations
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                if !rule.enabled {
                    return false;
                }
                let bot_enabled = self
                    .bots
                    .iter()
                    .find(|b| b.id == rule.bot_id)
                    .is_some_and(|b| b.enabled);
                if !bot_enabled {
                    return false;
                }
                if rule
                    .last_run_at
                    .is_some_and(|last| last / 60_000 == current_minute)
                {
                    return false;
                }
                matches_cron(&rule.schedule, now_ms)
            })
            .map(|(idx, _)| idx)
            .collect();

        let mut logs = Vec::with_capacity(due_indices.len());
        for idx in due_indices {
            logs.push(self.execute_rule_at(idx, now_ms));
        }
        logs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_deck_home(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("magpie_deck_bot_test_{tag}_{}", Uuid::new_v4().simple()))
    }

    #[test]
    fn bot_center_seeds_steward_persists_crud_and_records_memory_history() {
        let home = temp_deck_home("persist");
        {
            let mut center = BotCenter::open(&home).unwrap();
            let bots = center.list_bots();
            assert_eq!(bots.len(), 1);
            assert_eq!(bots[0].id, "magpie-steward");
            assert_eq!(bots[0].name, "鹊枢值守管家");

            // Initial seed should have written SOUL.md, MEMORY.md, bot.json, and history
            let steward_dir = home.join("bots").join("magpie-steward");
            assert!(steward_dir.join("bot.json").is_file());
            assert!(steward_dir.join("SOUL.md").is_file());
            assert!(steward_dir.join("MEMORY.md").is_file());
            assert_eq!(center.list_memory_history("magpie-steward").len(), 2);

            // Update MEMORY.md and create a custom bot
            let mut steward = center.get_bot("magpie-steward").unwrap();
            steward.memory_md.push_str("\n- Completed Phase 3 check.");
            center.save_bot(steward).unwrap();
            let history = center.list_memory_history("magpie-steward");
            assert_eq!(history.len(), 3);
            assert_eq!(history[2].file, "MEMORY.md");
            assert!(history[2].content_snippet.contains("Phase 3 check"));

            let custom = BotProfile {
                id: "release-bot".to_string(),
                name: "发布巡检官".to_string(),
                aliases: vec!["@发布".to_string(), "rel".to_string(), "REL".to_string()],
                role: "release-guard".to_string(),
                agent: BotAgentBinding {
                    platform: AgentPlatformKind::ClaudeCode,
                    isolation: WorkspaceIsolationPolicy::DedicatedWorktree,
                    permission_ceiling: "execute".to_string(),
                    ..Default::default()
                },
                pet_id: Some("claude".to_string()),
                default_project_id: Some("proj_main".to_string()),
                default_agent_def_id: Some("claude-code".to_string()),
                provider_id: None,
                model: None,
                reasoning_effort: None,
                avatar_skin: None,
                auto_memory: false,
                channels: vec!["wecom".to_string()],
                enabled: true,
                soul_md: "# Release Guard".to_string(),
                memory_md: "# Notes".to_string(),
                created_at: 0,
                updated_at: 0,
            };
            let saved_custom = center.save_bot(custom).unwrap();
            assert_eq!(saved_custom.aliases, vec!["发布".to_string(), "rel".to_string()]);
            assert_eq!(saved_custom.agent.platform, AgentPlatformKind::ClaudeCode);
            assert_eq!(saved_custom.agent.isolation, WorkspaceIsolationPolicy::DedicatedWorktree);
            assert_eq!(saved_custom.pet_id.as_deref(), Some("claude"));
            assert_eq!(center.list_bots().len(), 2);
        }

        // Reopen from disk and verify persistence
        {
            let mut center = BotCenter::open(&home).unwrap();
            assert_eq!(center.list_bots().len(), 2);
            let rb = center.get_bot("release-bot").unwrap();
            assert_eq!(rb.name, "发布巡检官");
            assert_eq!(rb.default_project_id.as_deref(), Some("proj_main"));
            assert!(center
                .get_bot("magpie-steward")
                .unwrap()
                .memory_md
                .contains("Phase 3 check"));
            assert!(center.delete_bot("release-bot").unwrap());
            assert_eq!(center.list_bots().len(), 1);
        }

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn cron_matcher_and_precheck_skip_work_deterministically() {
        // 2026-01-01T00:00:00Z -> Thursday (dow=4), minute=0, hour=0, dom=1, month=1
        let midnight_ms: u64 = 1_767_225_600_000;
        assert!(matches_cron("@daily", midnight_ms));
        assert!(matches_cron("@hourly", midnight_ms));
        assert!(!matches_cron("@manual", midnight_ms));
        assert!(matches_cron("*/5 * * * *", midnight_ms));
        assert!(matches_cron("0 0 1 1 4", midnight_ms));
        assert!(!matches_cron("15 0 * * *", midnight_ms));
        assert!(matches_cron("*/5 * * * *", midnight_ms + 5 * 60_000));
        assert!(!matches_cron("*/5 * * * *", midnight_ms + 3 * 60_000));
        assert!(!matches_cron("invalid cron", midnight_ms));

        let home = temp_deck_home("precheck");
        let mut center = BotCenter::open(&home).unwrap();

        #[cfg(target_os = "windows")]
        let (fail_cmd, ok_cmd) = ("cmd /C exit 1", "cmd /C exit 0");
        #[cfg(not(target_os = "windows"))]
        let (fail_cmd, ok_cmd) = ("exit 1", "exit 0");

        let rule_skip = AutomationRule {
            id: "rule_skip".to_string(),
            bot_id: "magpie-steward".to_string(),
            name: "Skip when dirty".to_string(),
            schedule: "*/5 * * * *".to_string(),
            precheck_cmd: Some(fail_cmd.to_string()),
            action_kind: "look_around_readonly".to_string(),
            target_project_id: None,
            enabled: true,
            last_run_at: None,
            last_status: None,
            last_output: None,
        };
        let rule_ok = AutomationRule {
            id: "rule_ok".to_string(),
            bot_id: "magpie-steward".to_string(),
            name: "Memory consolidate".to_string(),
            schedule: "@hourly".to_string(),
            precheck_cmd: Some(ok_cmd.to_string()),
            action_kind: "memory_consolidate".to_string(),
            target_project_id: None,
            enabled: true,
            last_run_at: None,
            last_status: None,
            last_output: None,
        };

        center.save_automation(rule_skip).unwrap();
        center.save_automation(rule_ok).unwrap();

        let logs = center.tick_due_automations(midnight_ms);
        assert_eq!(logs.len(), 2);
        let skip_log = logs.iter().find(|l| l.rule_id == "rule_skip").unwrap();
        let ok_log = logs.iter().find(|l| l.rule_id == "rule_ok").unwrap();
        assert_eq!(skip_log.status, "skipped_precheck");
        assert_eq!(ok_log.status, "ok");

        // Same minute does not double-fire
        assert!(center.tick_due_automations(midnight_ms + 20_000).is_empty());

        // Manual trigger works even for @manual or immediate run
        let manual = center.run_automation_now("rule_skip").unwrap();
        assert_eq!(manual.status, "skipped_precheck");
        assert_eq!(center.list_automation_runs(Some("rule_skip")).len(), 2);

        let _ = fs::remove_dir_all(&home);
    }
}
