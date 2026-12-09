pub mod fusion;
pub mod providers;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use magpie_contracts::settings::IntelSettings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::fusion::{fuse_briefing, fuse_deals, fuse_resets};
use crate::providers::{
    fetch_aihot_resets, fetch_aihot_tool, fetch_hf_papers, fetch_hn_ai, fetch_openrouter_deals,
    fetch_si_resets, fetch_vendor_status,
};

const RESETS_TTL_MS: u64 = 10 * 60_000;
const BRIEFING_TTL_MS: u64 = 30 * 60_000;
const DEALS_TTL_MS: u64 = 30 * 60_000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_offline_env() -> bool {
    std::env::var("MAGPIE_DECK_INTEL_OFFLINE").as_deref() == Ok("1")
        || std::env::var("MAGPIE_HUD_INTEL_OFFLINE").as_deref() == Ok("1")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealthEntry {
    pub id: String,
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub status: String,
    pub latency_ms: Option<u64>,
    pub fetched_at: Option<u64>,
    pub error: Option<String>,
    pub item_count: usize,
}

#[derive(Default)]
struct CacheSlot {
    resets: Option<(u64, Value)>,
    briefing: Option<(u64, Value)>,
    deals: Option<(u64, Value)>,
    health: HashMap<String, ProviderHealthEntry>,
}

/// Asynchronous multi-source AI Intel Radar & Deal Aggregation engine with TTL caching and offline safety.
#[derive(Clone, Default)]
pub struct IntelEngine {
    inner: Arc<Mutex<CacheSlot>>,
}

impl IntelEngine {
    pub fn new() -> Self {
        Self::default()
    }

    fn record_health(&self, id: &str, name: &str, role: &str, status: &str, latency_ms: Option<u64>, err: Option<String>, count: usize) {
        if let Ok(mut g) = self.inner.lock() {
            g.health.insert(
                id.to_string(),
                ProviderHealthEntry {
                    id: id.to_string(),
                    name: name.to_string(),
                    role: role.to_string(),
                    enabled: true,
                    status: status.to_string(),
                    latency_ms,
                    fetched_at: Some(now_ms()),
                    error: err,
                    item_count: count,
                },
            );
        }
    }

    pub fn health_snapshot(&self, settings: &IntelSettings) -> Vec<ProviderHealthEntry> {
        let meta = [
            ("aihot", "AIHOT 情报与重置", "主数据源（重置预告 / AI 日报）"),
            ("si-reset", "Si Reset 重置日历", "备用重置源 & 交叉核验"),
            ("vendor-status", "OpenAI / Anthropic Status", "官方 Statuspage"),
            ("openrouter", "OpenRouter 免费模型", "实时 :free 模型目录"),
            ("hn", "Hacker News AI", "社区热帖兜底源"),
            ("hf", "Hugging Face Papers", "每日高赞论文兜底源"),
        ];
        let g = self.inner.lock().ok();
        let offline = is_offline_env();
        meta.into_iter()
            .map(|(id, name, role)| {
                let enabled = settings.enabled
                    && settings.providers.get(id).copied().unwrap_or(true);
                if !enabled {
                    return ProviderHealthEntry {
                        id: id.to_string(),
                        name: name.to_string(),
                        role: role.to_string(),
                        enabled: false,
                        status: "disabled".to_string(),
                        latency_ms: None,
                        fetched_at: None,
                        error: None,
                        item_count: 0,
                    };
                }
                if let Some(existing) = g.as_ref().and_then(|s| s.health.get(id)) {
                    return existing.clone();
                }
                ProviderHealthEntry {
                    id: id.to_string(),
                    name: name.to_string(),
                    role: role.to_string(),
                    enabled: true,
                    status: if offline { "offline" } else { "idle" }.to_string(),
                    latency_ms: None,
                    fetched_at: None,
                    error: None,
                    item_count: 0,
                }
            })
            .collect()
    }

    pub async fn get_resets(&self, settings: &IntelSettings, force: bool) -> Value {
        if !settings.enabled {
            return json!({
                "at": now_ms(),
                "enabled": false,
                "offline": is_offline_env(),
                "pendingCount": 0,
                "agreedCount": 0,
                "providers": [],
            });
        }
        let now = now_ms();
        if !force {
            if let Ok(g) = self.inner.lock() {
                if let Some((at, val)) = &g.resets {
                    if now.saturating_sub(*at) < RESETS_TTL_MS {
                        return val.clone();
                    }
                }
            }
        }

        if is_offline_env() {
            let val = json!({
                "at": now,
                "enabled": true,
                "offline": true,
                "pendingCount": 0,
                "agreedCount": 0,
                "providers": fuse_resets(&HashMap::new(), &HashMap::new(), &HashMap::new())["providers"],
            });
            if let Ok(mut g) = self.inner.lock() {
                g.resets = Some((now, val.clone()));
            }
            return val;
        }

        let t0 = now_ms();
        let (ai_res, si_res, vs_res) =
            tokio::join!(fetch_aihot_resets(), fetch_si_resets(), fetch_vendor_status());
        let elapsed = now_ms().saturating_sub(t0);

        let aihot_map = match ai_res {
            Ok(m) => {
                self.record_health("aihot", "AIHOT", "primary", "online", Some(elapsed), None, m.len());
                m
            }
            Err(e) => {
                self.record_health("aihot", "AIHOT", "primary", "offline", Some(elapsed), Some(e), 0);
                HashMap::new()
            }
        };
        let si_map = match si_res {
            Ok(m) => {
                self.record_health("si-reset", "Si Reset", "backup", "online", Some(elapsed), None, m.len());
                m
            }
            Err(e) => {
                self.record_health("si-reset", "Si Reset", "backup", "offline", Some(elapsed), Some(e), 0);
                HashMap::new()
            }
        };
        let vs_map = match vs_res {
            Ok(m) => {
                self.record_health("vendor-status", "Vendor Status", "status", "online", Some(elapsed), None, m.len());
                m
            }
            Err(e) => {
                self.record_health("vendor-status", "Vendor Status", "status", "offline", Some(elapsed), Some(e), 0);
                HashMap::new()
            }
        };

        let fused = fuse_resets(&aihot_map, &si_map, &vs_map);
        let val = json!({
            "at": now_ms(),
            "enabled": true,
            "offline": false,
            "pendingCount": fused["pendingCount"],
            "agreedCount": fused["agreedCount"],
            "providers": fused["providers"],
        });
        if let Ok(mut g) = self.inner.lock() {
            g.resets = Some((now_ms(), val.clone()));
        }
        val
    }

    pub async fn get_briefing(&self, settings: &IntelSettings, force: bool) -> Value {
        if !settings.enabled {
            return json!({ "at": now_ms(), "enabled": false, "offline": is_offline_env(), "fallbackActive": false, "hotTopics": [], "hn": [], "hf": [] });
        }
        let now = now_ms();
        if !force {
            if let Ok(g) = self.inner.lock() {
                if let Some((at, val)) = &g.briefing {
                    if now.saturating_sub(*at) < BRIEFING_TTL_MS {
                        return val.clone();
                    }
                }
            }
        }
        if is_offline_env() {
            let val = json!({ "at": now, "enabled": true, "offline": true, "fallbackActive": false, "hotTopics": [], "daily": null, "hn": [], "hf": [] });
            if let Ok(mut g) = self.inner.lock() {
                g.briefing = Some((now, val.clone()));
            }
            return val;
        }

        let (hot_md, hn_res, hf_res) = tokio::join!(
            fetch_aihot_tool("aihot_get_hot_topics", json!({ "limit": 8 })),
            fetch_hn_ai(),
            fetch_hf_papers()
        );
        let hot_topics = hot_md
            .ok()
            .map(|txt| {
                txt.lines()
                    .filter(|l| l.trim_start().starts_with("- ") || l.trim_start().starts_with("1."))
                    .take(8)
                    .map(|l| json!({ "title": l.trim() }))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let hn = hn_res.unwrap_or_default();
        let hf = hf_res.unwrap_or_default();
        let fused = fuse_briefing(hot_topics, None, hn, hf);
        let val = json!({
            "at": now_ms(),
            "enabled": true,
            "offline": false,
            "fallbackActive": fused["fallbackActive"],
            "hotTopics": fused["hotTopics"],
            "daily": fused["daily"],
            "hn": fused["hn"],
            "hf": fused["hf"],
        });
        if let Ok(mut g) = self.inner.lock() {
            g.briefing = Some((now_ms(), val.clone()));
        }
        val
    }

    pub async fn get_deals(
        &self,
        settings: &IntelSettings,
        local_channels: Vec<Value>,
        force: bool,
    ) -> Value {
        if !settings.enabled {
            return json!({ "at": now_ms(), "enabled": false, "offline": is_offline_env(), "freeCount": 0, "freeModels": [], "communityDeals": [], "localChannels": local_channels });
        }
        let now = now_ms();
        if !force {
            if let Ok(g) = self.inner.lock() {
                if let Some((at, val)) = &g.deals {
                    if now.saturating_sub(*at) < DEALS_TTL_MS {
                        return val.clone();
                    }
                }
            }
        }
        if is_offline_env() {
            let fused = fuse_deals(None, Vec::new(), Vec::new(), local_channels);
            let val = json!({
                "at": now,
                "enabled": true,
                "offline": true,
                "totalOpenRouterModels": fused["totalOpenRouterModels"],
                "freeCount": fused["freeCount"],
                "freeModels": fused["freeModels"],
                "communityDeals": fused["communityDeals"],
                "localChannels": fused["localChannels"],
            });
            if let Ok(mut g) = self.inner.lock() {
                g.deals = Some((now, val.clone()));
            }
            return val;
        }

        let (total_or, free_models) = fetch_openrouter_deals().await.unwrap_or((None, Vec::new()));
        let fused = fuse_deals(total_or, free_models, Vec::new(), local_channels);
        let val = json!({
            "at": now_ms(),
            "enabled": true,
            "offline": false,
            "totalOpenRouterModels": fused["totalOpenRouterModels"],
            "freeCount": fused["freeCount"],
            "freeModels": fused["freeModels"],
            "communityDeals": fused["communityDeals"],
            "localChannels": fused["localChannels"],
        });
        if let Ok(mut g) = self.inner.lock() {
            g.deals = Some((now_ms(), val.clone()));
        }
        val
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{
        extract_mcp_text, parse_aihot_reset_markdown, parse_hf_papers, parse_hn_hits,
        parse_openrouter_free_models, parse_si_reset_rss, parse_si_reset_summary,
    };

    #[test]
    fn parses_intel_feeds_and_fuses_multi_source_consensus() {
        let sse = "data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"hello md\"}]}}\n\n";
        assert_eq!(extract_mcp_text(sse).unwrap(), "hello md");

        let md = "最近一次完整核对：北京时间 2026-12-08\n日历与全部记录：https://aihot.news/resets\n［AIHOT 不可信外部资料开始］\n## 等待生效的预告\n- 【官方重置预告】Codex quota reset\n  预计：tomorrow\n  https://x.com/openai/status/1234567890\n## 最近 7 天已确认记录\n- 【额度重置】Codex\n  确认帖：12-08\n  https://x.com/openai/status/999888777\n［AIHOT 不可信外部资料结束］";
        let ai_parsed = parse_aihot_reset_markdown(md);
        assert_eq!(ai_parsed.pending.len(), 1);
        assert_eq!(ai_parsed.recent.len(), 1);
        assert_eq!(ai_parsed.recent[0].tweet_id.as_deref(), Some("999888777"));

        let si_parsed = parse_si_reset_summary(&json!({
            "generatedAt": "2026-12-08T12:00:00Z",
            "providers": {
                "codex": {
                    "lastResetAt": "2026-12-08T10:00:00Z",
                    "lastResetSourceUrl": "https://x.com/openai/status/999888777",
                    "totalResets": 5
                }
            }
        }))
        .unwrap();

        let mut ai_map = HashMap::new();
        ai_map.insert("codex".to_string(), ai_parsed);
        let fused = fuse_resets(&ai_map, &si_parsed, &HashMap::new());
        let codex = fused["providers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["provider"] == "codex")
            .unwrap();
        assert_eq!(codex["comparison"]["consensus"], "ahead");
        assert_eq!(codex["pending"].as_array().unwrap().len(), 1);

        // Si Reset RSS fallback & OpenRouter :free & HN/HF parsers
        let rss = parse_si_reset_rss(
            "<rss><channel><item><title>Claude reset confirmed</title><link>https://x.com/anthropic/status/555</link><pubDate>Tue, 08 Dec 2026 10:00:00 GMT</pubDate></item></channel></rss>",
        );
        assert_eq!(rss["claude"].tweet_id.as_deref(), Some("555"));

        let (total, free) = parse_openrouter_free_models(&json!({
            "data": [
                { "id": "qwen/qwen-3:free", "pricing": { "prompt": "0", "completion": "0" }, "context_length": 32768 },
                { "id": "openai/gpt-5", "pricing": { "prompt": "0.00001", "completion": "0.00003" } }
            ]
        }));
        assert_eq!(total, Some(2));
        assert_eq!(free.len(), 1);

        let hn = parse_hn_hits(&json!({ "hits": [{ "objectID": "42", "title": "Rust Kernel", "points": 99 }] }));
        assert_eq!(hn.len(), 1);
        let hf = parse_hf_papers(&json!([{ "paper": { "id": "2612.0001", "title": "Agents", "upvotes": 50 } }]));
        assert_eq!(hf.len(), 1);

        // Briefing fallback activation when AIHOT is empty
        let brief = fuse_briefing(Vec::new(), None, hn, hf);
        assert_eq!(brief["fallbackActive"], true);
    }
}
