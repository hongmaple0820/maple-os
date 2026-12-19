//! Native `@hongmaple0820/memloom` (100% `dsh-mnemon` compatible) L0–L3 Tiered Memory Bridge.
//!
//! Reads and atomically writes zero-SQLite Memloom stores (`runtime/memories.json` +
//! `documents/index.json` + `documents/active/*.md`), provides byte-budgeted L0/L1/L2 hybrid
//! recall (keyword + CJK bigram + pinned/critical priority boost), and runs Anti-Rot 2.0 path
//! anchor health verification.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemloomRuntimeFile {
    #[serde(default = "default_v1")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<MemloomRuntimeEntry>,
}

fn default_v1() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemloomRuntimeEntry {
    pub content: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default = "default_target")]
    pub target: String, // "user" | "memory"
    #[serde(default = "default_importance")]
    pub importance: String, // "critical" | "high" | "normal" | "low"
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Value>,
}

fn default_target() -> String {
    "memory".to_string()
}

fn default_importance() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemloomItemView {
    pub tier: String, // "L0" | "L1" | "L2" | "L3"
    pub source: String, // "runtime" | "vault"
    pub target: String,
    pub importance: String,
    pub pinned: bool,
    pub content: String,
    pub updated_at: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemloomAntiRotIssue {
    pub memory_snippet: String,
    pub missing_anchor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemloomStatusReport {
    pub detected: bool,
    pub root_dir: Option<String>,
    pub mcp_script_path: Option<String>,
    pub l0_count: usize,
    pub l1_count: usize,
    pub l2_vault_docs: usize,
    pub l3_archived_docs: usize,
    pub total_runtime_entries: usize,
    pub anti_rot_healthy_anchors: usize,
    pub anti_rot_stale_anchors: usize,
    pub anti_rot_issues: Vec<MemloomAntiRotIssue>,
}

pub fn classify_runtime_tier(entry: &MemloomRuntimeEntry) -> &'static str {
    if entry.pinned || entry.importance.eq_ignore_ascii_case("critical") {
        "L0"
    } else if entry.importance.eq_ignore_ascii_case("high") || entry.target == "user" {
        "L1"
    } else {
        "L2"
    }
}

fn tokenize_query(text: &str) -> HashSet<String> {
    let mut toks = HashSet::new();
    let lower = text.to_ascii_lowercase();

    // ASCII word tokens
    let mut cur = String::new();
    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
            cur.push(ch);
        } else if !cur.is_empty() {
            if cur.len() >= 2 {
                toks.insert(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        toks.insert(cur);
    }

    // CJK bigrams for Chinese/Japanese recall
    let cjk: Vec<char> = text
        .chars()
        .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
        .collect();
    for win in cjk.windows(2) {
        let mut s = String::new();
        s.push(win[0]);
        s.push(win[1]);
        toks.insert(s);
    }
    if cjk.len() == 1 {
        toks.insert(cjk[0].to_string());
    }
    toks
}

fn score_entry(entry: &MemloomRuntimeEntry, query_tokens: &HashSet<String>) -> f64 {
    let tier = classify_runtime_tier(entry);
    let mut score = match tier {
        "L0" => 4.0,
        "L1" => 2.0,
        _ => 0.8,
    };
    if query_tokens.is_empty() {
        return score;
    }
    let content_lower = entry.content.to_ascii_lowercase();
    let mut hits = 0usize;
    for tok in query_tokens {
        if content_lower.contains(tok) || entry.content.contains(tok) {
            hits += 1;
        }
    }
    score += (hits as f64) * 3.5;
    score
}

fn extract_path_anchors(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_tick = false;
    let mut buf = String::new();
    for ch in text.chars() {
        if ch == '`' {
            if in_tick {
                let s = buf.trim().to_string();
                if (s.contains('/') || s.contains('\\'))
                    && !s.contains(' ')
                    && !s.starts_with("http")
                    && !s.contains('<')
                    && s.len() <= 120
                    && s.contains('.')
                {
                    out.push(s);
                }
                buf.clear();
            }
            in_tick = !in_tick;
        } else if in_tick {
            buf.push(ch);
        }
    }
    out
}

pub struct MemloomBridge {
    override_root: Option<PathBuf>,
}

impl MemloomBridge {
    pub fn auto_detect() -> Self {
        Self {
            override_root: None,
        }
    }

    pub fn with_root(root: PathBuf) -> Self {
        Self {
            override_root: Some(root),
        }
    }

    /// Resolves Memloom data root following `@hongmaple0820/memloom` precedence:
    /// 1. Explicit `override_root` or `MAPLE_MEMLOOM_ROOT` env var
    /// 2. `~/.memloom-root.json` (`root` / `customRoot`)
    /// 3. `~/.mnemon` (auto-detected if present)
    /// 4. `~/.memloom`
    pub fn resolve_root(&self) -> Option<PathBuf> {
        if let Some(ref r) = self.override_root {
            return Some(r.clone());
        }
        if let Ok(env_root) = std::env::var("MAPLE_MEMLOOM_ROOT") {
            let trimmed = env_root.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        let home = dirs::home_dir()?;
        let root_cfg = home.join(".memloom-root.json");
        if let Ok(raw) = fs::read_to_string(&root_cfg) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(p) = v
                    .get("customRoot")
                    .or_else(|| v.get("root"))
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    return Some(PathBuf::from(p));
                }
            }
        }
        let mnemon = home.join(".mnemon");
        if mnemon.is_dir() {
            return Some(mnemon);
        }
        let memloom = home.join(".memloom");
        if memloom.is_dir() {
            return Some(memloom);
        }
        None
    }

    fn read_runtime_file(&self, root: &Path) -> MemloomRuntimeFile {
        let p = root.join("runtime").join("memories.json");
        fs::read_to_string(&p)
            .ok()
            .and_then(|raw| serde_json::from_str::<MemloomRuntimeFile>(&raw).ok())
            .unwrap_or(MemloomRuntimeFile {
                version: 1,
                entries: Vec::new(),
            })
    }

    pub fn status(&self, workspace_for_antirot: Option<&Path>) -> MemloomStatusReport {
        let Some(root) = self.resolve_root() else {
            return MemloomStatusReport {
                detected: false,
                root_dir: None,
                mcp_script_path: None,
                l0_count: 0,
                l1_count: 0,
                l2_vault_docs: 0,
                l3_archived_docs: 0,
                total_runtime_entries: 0,
                anti_rot_healthy_anchors: 0,
                anti_rot_stale_anchors: 0,
                anti_rot_issues: Vec::new(),
            };
        };

        let rt = self.read_runtime_file(&root);
        let mut l0 = 0usize;
        let mut l1 = 0usize;
        let mut healthy_anchors = 0usize;
        let mut stale_anchors = 0usize;
        let mut issues = Vec::new();

        for e in &rt.entries {
            match classify_runtime_tier(e) {
                "L0" => l0 += 1,
                "L1" => l1 += 1,
                _ => {}
            }
            if let Some(ws) = workspace_for_antirot {
                for anchor in extract_path_anchors(&e.content) {
                    let cand = Path::new(&anchor);
                    let exists = if cand.is_absolute() {
                        cand.exists()
                    } else {
                        ws.join(cand).exists()
                    };
                    if exists {
                        healthy_anchors += 1;
                    } else {
                        stale_anchors += 1;
                        if issues.len() < 12 {
                            issues.push(MemloomAntiRotIssue {
                                memory_snippet: e.content.chars().take(80).collect(),
                                missing_anchor: anchor,
                            });
                        }
                    }
                }
            }
        }

        let count_md = |dir: PathBuf| -> usize {
            fs::read_dir(dir)
                .ok()
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| {
                            e.path()
                                .extension()
                                .and_then(|s| s.to_str())
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                        })
                        .count()
                })
                .unwrap_or(0)
        };

        let l2_docs = count_md(root.join("documents").join("active"));
        let l3_docs = count_md(root.join("documents").join("archived"));
        let mcp_script = root.join("bin").join("memloom-mcp.mjs");

        MemloomStatusReport {
            detected: root.is_dir(),
            root_dir: Some(root.to_string_lossy().to_string()),
            mcp_script_path: mcp_script
                .is_file()
                .then(|| mcp_script.to_string_lossy().to_string()),
            l0_count: l0,
            l1_count: l1,
            l2_vault_docs: l2_docs,
            l3_archived_docs: l3_docs,
            total_runtime_entries: rt.entries.len(),
            anti_rot_healthy_anchors: healthy_anchors,
            anti_rot_stale_anchors: stale_anchors,
            anti_rot_issues: issues,
        }
    }

    /// Hybrid L0–L3 recall bounded by `max_bytes` & `limit`.
    pub fn recall(&self, query: &str, limit: usize, max_bytes: usize) -> Vec<MemloomItemView> {
        let Some(root) = self.resolve_root() else {
            return Vec::new();
        };
        let rt = self.read_runtime_file(&root);
        let q_tokens = tokenize_query(query);

        let mut scored: Vec<MemloomItemView> = rt
            .entries
            .iter()
            .map(|e| MemloomItemView {
                tier: classify_runtime_tier(e).to_string(),
                source: "runtime".to_string(),
                target: e.target.clone(),
                importance: e.importance.clone(),
                pinned: e.pinned,
                content: e.content.clone(),
                updated_at: e.updated_at.clone(),
                score: score_entry(e, &q_tokens),
            })
            .collect();

        // Also scan active Knowledge Vault markdown titles/snippets for L2 recall
        let active_dir = root.join("documents").join("active");
        if let Ok(rd) = fs::read_dir(&active_dir) {
            for entry in rd.flatten().take(40) {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) != Some("md") {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&p) else {
                    continue;
                };
                let snippet: String = raw.chars().take(360).collect();
                let mut hit_score = 0.5;
                if !q_tokens.is_empty() {
                    let lower = snippet.to_ascii_lowercase();
                    for tok in &q_tokens {
                        if lower.contains(tok) || snippet.contains(tok) {
                            hit_score += 3.0;
                        }
                    }
                }
                if hit_score > 1.0 || q_tokens.is_empty() {
                    let fname = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    scored.push(MemloomItemView {
                        tier: "L2".to_string(),
                        source: "vault".to_string(),
                        target: fname,
                        importance: "normal".to_string(),
                        pinned: false,
                        content: snippet,
                        updated_at: String::new(),
                        score: hit_score,
                    });
                }
            }
        }

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut out = Vec::new();
        let mut used_bytes = 0usize;
        let cap_items = limit.clamp(1, 50);
        let cap_bytes = max_bytes.clamp(512, 64 * 1024);
        for item in scored {
            if out.len() >= cap_items {
                break;
            }
            let sz = item.content.len();
            if !out.is_empty() && used_bytes + sz > cap_bytes {
                continue;
            }
            used_bytes += sz;
            out.push(item);
        }
        out
    }

    /// Atomically appends a memory entry to Memloom `runtime/memories.json` (`version: 1` schema).
    pub fn remember(
        &self,
        content: &str,
        target: &str,
        importance: &str,
        pinned: bool,
    ) -> Result<MemloomRuntimeEntry, String> {
        let clean = content.trim();
        if clean.is_empty() {
            return Err("memory content must not be empty".to_string());
        }
        let root = self
            .resolve_root()
            .or_else(|| dirs::home_dir().map(|h| h.join(".memloom")))
            .ok_or_else(|| "cannot resolve Memloom root directory".to_string())?;
        let runtime_dir = root.join("runtime");
        fs::create_dir_all(&runtime_dir)
            .map_err(|e| format!("create memloom runtime dir failed: {e}"))?;

        let mut file_data = self.read_runtime_file(&root);
        let now_iso = Utc::now().to_rfc3339();
        let norm_target = if target == "user" { "user" } else { "memory" };
        let norm_imp = match importance.trim().to_ascii_lowercase().as_str() {
            "critical" => "critical",
            "high" => "high",
            "low" => "low",
            _ => "normal",
        };
        let entry = MemloomRuntimeEntry {
            content: clean.to_string(),
            created_at: now_iso.clone(),
            updated_at: now_iso.clone(),
            target: norm_target.to_string(),
            importance: norm_imp.to_string(),
            pinned,
            origin: Some(json!({
                "source": "maple-os",
                "at": now_iso,
            })),
        };
        file_data.entries.insert(0, entry.clone());

        let dest = runtime_dir.join("memories.json");
        let tmp = runtime_dir.join(format!("memories.json.{}.tmp", uuid::Uuid::new_v4().simple()));
        let serialized = serde_json::to_string_pretty(&file_data).map_err(|e| e.to_string())?;
        fs::write(&tmp, serialized.as_bytes()).map_err(|e| format!("write memloom tmp failed: {e}"))?;
        fs::rename(&tmp, &dest).map_err(|e| format!("atomic commit memloom failed: {e}"))?;
        Ok(entry)
    }

    /// Formats a byte-budgeted L0/L1/L2 memory block ready for prompt injection.
    pub fn build_context_block(&self, query: &str, max_bytes: usize) -> String {
        let items = self.recall(query, 8, max_bytes);
        if items.is_empty() {
            return String::new();
        }
        let mut lines = vec!["## Memloom Tiered Memory (L0-L2)".to_string()];
        for it in items {
            lines.push(format!("- [{}|{}] {}", it.tier, it.importance, it.content));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memloom_bridge_reads_writes_recalls_and_runs_antirot_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "maple-memloom-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let ws = dir.join("ws");
        fs::create_dir_all(&ws).unwrap();
        fs::write(ws.join("src_ok.rs"), "// ok").unwrap();

        let bridge = MemloomBridge::with_root(dir.join("memloom-home"));
        bridge
            .remember(
                "Always check `src_ok.rs` and avoid stale `ghost/missing.rs` for OAuth PKCE.",
                "user",
                "critical",
                true,
            )
            .unwrap();
        bridge
            .remember("Use 44px frosted glass topbar in MapleOS.", "memory", "high", false)
            .unwrap();

        let st = bridge.status(Some(&ws));
        assert!(st.detected);
        assert_eq!(st.l0_count, 1);
        assert_eq!(st.l1_count, 1);
        assert_eq!(st.anti_rot_stale_anchors, 1);

        let recalled = bridge.recall("OAuth PKCE", 5, 4096);
        assert!(!recalled.is_empty());
        assert_eq!(recalled[0].tier, "L0");
        assert!(recalled[0].content.contains("OAuth PKCE"));

        let _ = fs::remove_dir_all(&dir);
    }
}
