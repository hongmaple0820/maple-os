use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use crate::fusion::{AihotProviderResets, ResetRecord, SiResetProvider, VendorStatusSummary};

const AIHOT_MCP_URL: &str = "https://aihot.news/api/mcp";
const SI_RESET_SUMMARY_URL: &str = "https://si-reset.com/data/summary.json";
const SI_RESET_RSS_URL: &str = "https://si-reset.com/rss.xml";
const OPENROUTER_MODELS_URL: &str = "https://openrouter.ai/api/v1/models";
const DEFAULT_TIMEOUT: Duration = Duration::from_millis(5500);

pub fn extract_tweet_id(url: &str) -> Option<String> {
    let idx = url.to_ascii_lowercase().find("/status/")?;
    let rest = &url[idx + "/status/".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!digits.is_empty()).then_some(digits)
}

pub fn extract_mcp_text(raw: &str) -> Result<String, String> {
    let txt = raw.trim();
    if txt.is_empty() {
        return Ok(String::new());
    }
    let mut payloads = Vec::new();
    for line in txt.lines() {
        let t = line.trim();
        if let Some(after) = t.strip_prefix("data:") {
            let j = after.trim();
            if !j.is_empty() && j != "[DONE]" {
                payloads.push(j);
            }
        }
    }
    if payloads.is_empty() && txt.starts_with('{') {
        payloads.push(txt);
    }
    for p in payloads {
        if let Ok(parsed) = serde_json::from_str::<Value>(p) {
            if let Some(err) = parsed.get("error") {
                let msg = err
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("AIHOT MCP error");
                return Err(msg.to_string());
            }
            if let Some(arr) = parsed.pointer("/result/content").and_then(|v| v.as_array()) {
                let texts: Vec<&str> = arr
                    .iter()
                    .filter(|c| c.get("type").and_then(|v| v.as_str()) == Some("text"))
                    .filter_map(|c| c.get("text").and_then(|v| v.as_str()))
                    .collect();
                if !texts.is_empty() {
                    return Ok(texts.join("\n"));
                }
            }
            if let Some(s) = parsed.get("result").and_then(|v| v.as_str()) {
                return Ok(s.to_string());
            }
        }
    }
    Ok(String::new())
}

fn unwrap_external_block(md: &str) -> &str {
    const START: &str = "［AIHOT 不可信外部资料开始］";
    const END: &str = "［AIHOT 不可信外部资料结束］";
    if let (Some(s), Some(e)) = (md.find(START), md.find(END)) {
        if e > s + START.len() {
            return md[s + START.len()..e].trim();
        }
    }
    md
}

fn parse_reset_item_block(block: &str, section_type: &str) -> Option<ResetRecord> {
    let lines: Vec<&str> = block
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    let header = lines[0].trim_start_matches('-').trim();
    if header.contains("目前没有新的待生效预告") || header.contains("最近 7 天没有新的") {
        return None;
    }

    let (kind_label, title) = if let Some(rest) = header.strip_prefix('【') {
        if let Some(end) = rest.find('】') {
            (&rest[..end], rest[end + '】'.len_utf8()..].trim().to_string())
        } else {
            ("", header.to_string())
        }
    } else {
        ("", header.to_string())
    };
    let kind = if kind_label.contains('卡') {
        "reset_card"
    } else {
        "quota_reset"
    };

    let mut window_text = String::new();
    let mut confirm_time = String::new();
    let mut scope = String::new();
    let mut author = String::new();
    let mut post_time = String::new();
    let mut quote = String::new();
    let mut post_url = String::new();
    let mut status = if section_type == "pending" {
        "pending_forecast"
    } else {
        "confirmed"
    };

    for &line in lines.iter().skip(1) {
        if let Some(w) = line.strip_prefix("预计：") {
            window_text = w.trim().to_string();
        } else if let Some(c) = line.strip_prefix("确认帖：") {
            confirm_time = c.trim().to_string();
            status = "confirmed";
        } else if line.starts_with("已核实") {
            if let Some((_, val)) = line.split_once('：') {
                confirm_time = val.trim().to_string();
            }
            status = "verified";
        } else if line.starts_with("推算") {
            if window_text.is_empty() {
                if let Some((_, val)) = line.split_once('：') {
                    window_text = val.trim().to_string();
                }
            }
            if section_type != "pending" {
                status = "estimated";
            }
        } else if let Some(sc) = line.strip_prefix("适用范围：") {
            scope = sc.trim().to_string();
        } else if let Some((left, right)) = line.split_once("原帖（") {
            author = left.trim().to_string();
            if let Some((pt, rest_all)) = right.split_once("）：") {
                post_time = pt.trim().to_string();
                let trimmed_rest = rest_all.trim();
                if let Some(http_idx) = trimmed_rest.rfind("https://").or_else(|| trimmed_rest.rfind("http://")) {
                    post_url = trimmed_rest[http_idx..].trim().to_string();
                    quote = trimmed_rest[..http_idx].trim().to_string();
                } else {
                    quote = trimmed_rest.to_string();
                }
            }
        } else if post_url.is_empty() {
            for word in line.split_whitespace() {
                if word.starts_with("https://x.com/") || word.starts_with("https://twitter.com/") {
                    post_url = word.to_string();
                    break;
                }
            }
        }
    }

    let tweet_id = extract_tweet_id(&post_url);
    let id = tweet_id.clone().unwrap_or_else(|| {
        let key = if !confirm_time.is_empty() {
            &confirm_time
        } else if !window_text.is_empty() {
            &window_text
        } else {
            &title
        };
        format!("{kind}:{key}")
    });

    Some(ResetRecord {
        id,
        kind: kind.to_string(),
        status: status.to_string(),
        title,
        window_text,
        confirm_time,
        scope,
        author,
        post_time,
        quote,
        post_url,
        tweet_id,
        source_id: "aihot".to_string(),
    })
}

pub fn parse_aihot_reset_markdown(md: &str) -> AihotProviderResets {
    let checked_at = md.find("最近一次完整核对：北京时间").map(|idx| {
        let after = &md[idx + "最近一次完整核对：北京时间".len()..];
        after.lines().next().unwrap_or("").trim().trim_end_matches('。').to_string()
    });
    let calendar_url = md.find("日历与全部记录：").map(|idx| {
        let after = &md[idx + "日历与全部记录：".len()..];
        after.split_whitespace().next().unwrap_or("").to_string()
    });

    let inner = unwrap_external_block(md);
    let mut pending = Vec::new();
    let mut recent = Vec::new();

    for section in inner.split("\n## ") {
        let sec = section.trim_start_matches("## ").trim();
        if sec.is_empty() {
            continue;
        }
        let (heading, body) = sec.split_once('\n').unwrap_or((sec, ""));
        let sec_type = if heading.contains("等待生效") {
            "pending"
        } else {
            "recent"
        };

        let mut current_block = String::new();
        for line in body.lines() {
            if line.trim_start().starts_with("- ") {
                if !current_block.is_empty() {
                    if let Some(rec) = parse_reset_item_block(&current_block, sec_type) {
                        if sec_type == "pending" {
                            pending.push(rec);
                        } else {
                            recent.push(rec);
                        }
                    }
                    current_block.clear();
                }
            }
            if !current_block.is_empty() || line.trim_start().starts_with("- ") {
                current_block.push_str(line);
                current_block.push('\n');
            }
        }
        if !current_block.is_empty() {
            if let Some(rec) = parse_reset_item_block(&current_block, sec_type) {
                if sec_type == "pending" {
                    pending.push(rec);
                } else {
                    recent.push(rec);
                }
            }
        }
    }

    AihotProviderResets {
        checked_at,
        calendar_url,
        pending,
        recent,
        reset_count_90d: None,
        card_count_90d: None,
        last_reset_date: None,
    }
}

pub fn parse_si_reset_summary(json: &Value) -> Result<HashMap<String, SiResetProvider>, String> {
    let Some(providers) = json.get("providers").and_then(|v| v.as_object()) else {
        return Err("si-reset summary missing providers".to_string());
    };
    let mut by_provider = HashMap::new();
    let generated_at = json
        .get("generatedAt")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    for (k, v) in providers {
        let canonical = match k.to_ascii_lowercase().as_str() {
            "gemini" | "antigravity" => "antigravity",
            "codex" => "codex",
            "claude" => "claude",
            _ => continue,
        };
        let url = v
            .get("lastResetSourceUrl")
            .or_else(|| v.get("lastResetUrl"))
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        by_provider.insert(
            canonical.to_string(),
            SiResetProvider {
                provider: canonical.to_string(),
                account: v
                    .get("account")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string(),
                total_resets: v.get("totalResets").and_then(|x| x.as_u64()).map(|n| n as u32),
                banked_resets: v.get("bankedResets").and_then(|x| x.as_u64()).map(|n| n as u32),
                avg_interval_days: v.get("avgIntervalDays").and_then(|x| x.as_f64()),
                last_reset_at: v
                    .get("lastResetAt")
                    .and_then(|x| x.as_str())
                    .map(ToString::to_string),
                last_reset_type: v
                    .get("lastResetType")
                    .and_then(|x| x.as_str())
                    .unwrap_or("reset")
                    .to_string(),
                last_reset_scope: v
                    .get("lastResetScope")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string(),
                tweet_id: extract_tweet_id(&url),
                last_reset_url: url,
                last_reset_note: v
                    .get("lastResetNote")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string(),
                generated_at: generated_at.clone(),
                source_id: "si-reset".to_string(),
            },
        );
    }
    Ok(by_provider)
}

fn xml_tag_text(block: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(s) = block.find(&open) else {
        return String::new();
    };
    let rest = &block[s + open.len()..];
    let Some(e) = rest.find(&close) else {
        return String::new();
    };
    rest[..e]
        .trim()
        .trim_start_matches("<![CDATA[")
        .trim_end_matches("]]>")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

pub fn parse_si_reset_rss(xml: &str) -> HashMap<String, SiResetProvider> {
    let mut by_provider = HashMap::new();
    for part in xml.split("<item>").skip(1) {
        let blk = part.split("</item>").next().unwrap_or(part);
        let title = xml_tag_text(blk, "title");
        let pub_date = xml_tag_text(blk, "pubDate");
        let link = xml_tag_text(blk, "link");
        let low = title.to_ascii_lowercase();
        let canonical = if low.contains("gemini") || low.contains("antigravity") {
            "antigravity"
        } else if low.contains("codex") {
            "codex"
        } else if low.contains("claude") {
            "claude"
        } else {
            continue;
        };
        if by_provider.contains_key(canonical) {
            continue;
        }
        let iso = DateTime::parse_from_rfc2822(&pub_date)
            .map(|d| d.with_timezone(&Utc).to_rfc3339())
            .ok();
        by_provider.insert(
            canonical.to_string(),
            SiResetProvider {
                provider: canonical.to_string(),
                account: String::new(),
                total_resets: None,
                banked_resets: None,
                avg_interval_days: None,
                last_reset_at: iso.or_else(|| (!pub_date.is_empty()).then_some(pub_date)),
                last_reset_type: if low.contains("banked") {
                    "banked"
                } else {
                    "reset"
                }
                .to_string(),
                last_reset_scope: String::new(),
                tweet_id: extract_tweet_id(&link),
                last_reset_url: link,
                last_reset_note: title,
                generated_at: None,
                source_id: "si-reset-rss".to_string(),
            },
        );
    }
    by_provider
}

pub fn parse_statuspage_summary(provider: &str, json: &Value) -> VendorStatusSummary {
    let indicator = json
        .pointer("/status/indicator")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let description = json
        .pointer("/status/description")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let page_url = json
        .pointer("/page/url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let incidents = json
        .get("incidents")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    VendorStatusSummary {
        provider: provider.to_string(),
        healthy: indicator == "none",
        indicator,
        description,
        page_url,
        updated_at: json
            .pointer("/page/updated_at")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        incidents,
        source_id: "vendor-status".to_string(),
    }
}

pub fn parse_openrouter_free_models(json: &Value) -> (Option<usize>, Vec<Value>) {
    let Some(all) = json.get("data").and_then(|v| v.as_array()) else {
        return (None, Vec::new());
    };
    let mut items: Vec<(i64, Value)> = Vec::new();
    for m in all {
        let Some(id) = m.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if id == "openrouter/auto" {
            continue;
        }
        let p_zero = m.pointer("/pricing/prompt").and_then(|v| v.as_str()) == Some("0")
            || m.pointer("/pricing/prompt").and_then(|v| v.as_f64()) == Some(0.0);
        let c_zero = m.pointer("/pricing/completion").and_then(|v| v.as_str()) == Some("0")
            || m.pointer("/pricing/completion").and_then(|v| v.as_f64()) == Some(0.0);
        if !id.ends_with(":free") && !(p_zero && c_zero) {
            continue;
        }
        let created = m.get("created").and_then(|v| v.as_i64()).unwrap_or(0);
        let vendor = id.split('/').next().unwrap_or("openrouter");
        items.push((
            created,
            json!({
                "id": id,
                "name": m.get("name").and_then(|v| v.as_str()).unwrap_or(id),
                "vendor": vendor,
                "contextLength": m.get("context_length").and_then(|v| v.as_u64()),
                "description": m.get("description").and_then(|v| v.as_str()).unwrap_or("").chars().take(180).collect::<String>(),
                "url": format!("https://openrouter.ai/{}", id.trim_end_matches(":free")),
                "isFree": true,
                "sourceId": "openrouter",
            }),
        ));
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    (Some(all.len()), items.into_iter().map(|(_, v)| v).collect())
}

pub fn parse_hn_hits(json: &Value) -> Vec<Value> {
    let Some(hits) = json.get("hits").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    hits.iter()
        .filter_map(|h| {
            let id = h.get("objectID")?.as_str()?;
            let title = h.get("title")?.as_str()?;
            let hn_url = format!("https://news.ycombinator.com/item?id={id}");
            let url = h.get("url").and_then(|v| v.as_str()).unwrap_or(&hn_url);
            Some(json!({
                "id": id,
                "title": title,
                "url": url,
                "hnUrl": hn_url,
                "points": h.get("points").and_then(|v| v.as_u64()).unwrap_or(0),
                "comments": h.get("num_comments").and_then(|v| v.as_u64()).unwrap_or(0),
                "author": h.get("author").and_then(|v| v.as_str()).unwrap_or(""),
                "sourceId": "hn",
            }))
        })
        .collect()
}

pub fn parse_hf_papers(json: &Value) -> Vec<Value> {
    let Some(rows) = json.as_array() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|r| {
            let p = r.get("paper");
            let id = p.and_then(|x| x.get("id")).and_then(|v| v.as_str()).unwrap_or("");
            let title = r
                .get("title")
                .or_else(|| p.and_then(|x| x.get("title")))
                .and_then(|v| v.as_str())
                .unwrap_or(id);
            if id.is_empty() && title.is_empty() {
                return None;
            }
            Some(json!({
                "id": id,
                "title": title,
                "url": if id.is_empty() { "https://huggingface.co/papers".to_string() } else { format!("https://huggingface.co/papers/{id}") },
                "upvotes": p.and_then(|x| x.get("upvotes")).and_then(|v| v.as_u64()).unwrap_or(0),
                "summary": p.and_then(|x| x.get("ai_summary")).or_else(|| r.get("summary")).and_then(|v| v.as_str()).unwrap_or("").chars().take(220).collect::<String>(),
                "sourceId": "hf",
            }))
        })
        .collect()
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(DEFAULT_TIMEOUT)
        .user_agent("MagpieDeck/2.0")
        .build()
        .map_err(|e| e.to_string())
}

pub async fn fetch_aihot_tool(name: &str, args: Value) -> Result<String, String> {
    let client = http_client()?;
    let res = client
        .post(AIHOT_MCP_URL)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(
            json!({
                "jsonrpc": "2.0",
                "id": Utc::now().timestamp_millis(),
                "method": "tools/call",
                "params": { "name": name, "arguments": args }
            })
            .to_string(),
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let body = res.text().await.map_err(|e| e.to_string())?;
    let md = extract_mcp_text(&body)?;
    if md.is_empty() {
        return Err("empty MCP response".to_string());
    }
    Ok(md)
}

pub async fn fetch_aihot_resets() -> Result<HashMap<String, AihotProviderResets>, String> {
    let tools = [
        ("antigravity", "aihot_get_antigravity_resets"),
        ("codex", "aihot_get_codex_resets"),
        ("claude", "aihot_get_claude_resets"),
        ("grok", "aihot_get_grok_bot_resets"),
    ];
    let mut out = HashMap::new();
    for (prov, tool) in tools {
        if let Ok(md) = fetch_aihot_tool(tool, json!({})).await {
            out.insert(prov.to_string(), parse_aihot_reset_markdown(&md));
        }
    }
    if out.is_empty() {
        return Err("aihot reset endpoints unavailable".to_string());
    }
    Ok(out)
}

pub async fn fetch_si_resets() -> Result<HashMap<String, SiResetProvider>, String> {
    let client = http_client()?;
    if let Ok(res) = client.get(SI_RESET_SUMMARY_URL).send().await {
        if res.status().is_success() {
            if let Ok(txt) = res.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                    if let Ok(parsed) = parse_si_reset_summary(&v) {
                        return Ok(parsed);
                    }
                }
            }
        }
    }
    let rss = client
        .get(SI_RESET_RSS_URL)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !rss.status().is_success() {
        return Err(format!("HTTP {}", rss.status()));
    }
    let xml = rss.text().await.map_err(|e| e.to_string())?;
    let parsed = parse_si_reset_rss(&xml);
    if parsed.is_empty() {
        return Err("si-reset unavailable".to_string());
    }
    Ok(parsed)
}

pub async fn fetch_vendor_status() -> Result<HashMap<String, VendorStatusSummary>, String> {
    let client = http_client()?;
    let mut out = HashMap::new();
    for (prov, url) in [
        ("codex", "https://status.openai.com/api/v2/summary.json"),
        ("claude", "https://status.anthropic.com/api/v2/summary.json"),
    ] {
        if let Ok(res) = client.get(url).send().await {
            if res.status().is_success() {
                if let Ok(txt) = res.text().await {
                    if let Ok(j) = serde_json::from_str::<Value>(&txt) {
                        out.insert(prov.to_string(), parse_statuspage_summary(prov, &j));
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err("vendor status unavailable".to_string());
    }
    Ok(out)
}

pub async fn fetch_openrouter_deals() -> Result<(Option<usize>, Vec<Value>), String> {
    let client = http_client()?;
    let res = client
        .get(OPENROUTER_MODELS_URL)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let txt = res.text().await.map_err(|e| e.to_string())?;
    let j: Value = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    Ok(parse_openrouter_free_models(&j))
}

pub async fn fetch_hn_ai() -> Result<Vec<Value>, String> {
    let client = http_client()?;
    let since = Utc::now().timestamp() - 7 * 86_400;
    let url = format!(
        "https://hn.algolia.com/api/v1/search?query=AI&tags=story&numericFilters=points>50,created_at_i>{since}&hitsPerPage=12"
    );
    let res = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let txt = res.text().await.map_err(|e| e.to_string())?;
    let j: Value = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    Ok(parse_hn_hits(&j))
}

pub async fn fetch_hf_papers() -> Result<Vec<Value>, String> {
    let client = http_client()?;
    let res = client
        .get("https://huggingface.co/api/daily_papers?limit=12")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let txt = res.text().await.map_err(|e| e.to_string())?;
    let j: Value = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    Ok(parse_hf_papers(&j))
}
