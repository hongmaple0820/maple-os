use std::collections::HashSet;

use chrono::{DateTime, Datelike, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetRecord {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub window_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub confirm_time: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub post_time: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub post_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tweet_id: Option<String>,
    pub source_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AihotProviderResets {
    pub checked_at: Option<String>,
    pub calendar_url: Option<String>,
    pub pending: Vec<ResetRecord>,
    pub recent: Vec<ResetRecord>,
    pub reset_count_90d: Option<u32>,
    pub card_count_90d: Option<u32>,
    pub last_reset_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiResetProvider {
    pub provider: String,
    pub account: String,
    pub total_resets: Option<u32>,
    pub banked_resets: Option<u32>,
    pub avg_interval_days: Option<f64>,
    pub last_reset_at: Option<String>,
    pub last_reset_type: String,
    pub last_reset_scope: String,
    pub last_reset_url: String,
    pub tweet_id: Option<String>,
    pub last_reset_note: String,
    pub generated_at: Option<String>,
    pub source_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VendorStatusSummary {
    pub provider: String,
    pub indicator: String,
    pub description: String,
    pub page_url: String,
    pub updated_at: Option<String>,
    pub incidents: Vec<Value>,
    pub healthy: bool,
    pub source_id: String,
}

pub fn to_beijing_date_str(input: Option<&str>) -> Option<String> {
    let raw = input?.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.len() == 10 && raw.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }) {
        return Some(raw.to_string());
    }
    let dt = DateTime::parse_from_rfc3339(raw).ok()?;
    let bj = dt.with_timezone(&Utc) + Duration::hours(8);
    Some(format!("{:04}-{:02}-{:02}", bj.year(), bj.month(), bj.day()))
}

fn month_day_to_date_str(mmdd: &str) -> Option<String> {
    let bytes = mmdd.as_bytes();
    for i in 0..bytes.len().saturating_sub(4) {
        if bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2] == b'-'
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4].is_ascii_digit()
        {
            let slice = &mmdd[i..i + 5];
            return Some(format!("{:04}-{slice}", Utc::now().year()));
        }
    }
    None
}

fn build_si_latest(si: &SiResetProvider) -> ResetRecord {
    let date_str = to_beijing_date_str(si.last_reset_at.as_deref()).unwrap_or_default();
    let kind = if si.last_reset_type == "banked" {
        "reset_card"
    } else {
        "quota_reset"
    };
    let id = si
        .tweet_id
        .clone()
        .unwrap_or_else(|| format!("si:{}:{}", si.provider, if date_str.is_empty() { "last" } else { &date_str }));
    ResetRecord {
        id,
        kind: kind.to_string(),
        status: "confirmed".to_string(),
        title: if kind == "reset_card" {
            "重置卡已发放".to_string()
        } else {
            "官方额度重置记录".to_string()
        },
        window_text: String::new(),
        confirm_time: if date_str.is_empty() {
            si.last_reset_at.clone().unwrap_or_default()
        } else {
            date_str.clone()
        },
        scope: si.last_reset_scope.clone(),
        author: si.account.clone(),
        post_time: date_str,
        quote: si.last_reset_note.clone(),
        post_url: si.last_reset_url.clone(),
        tweet_id: si.tweet_id.clone(),
        source_id: si.source_id.clone(),
    }
}

pub fn fuse_resets(
    aihot: &std::collections::HashMap<String, AihotProviderResets>,
    si_reset: &std::collections::HashMap<String, SiResetProvider>,
    vendor_status: &std::collections::HashMap<String, VendorStatusSummary>,
) -> Value {
    let meta = [
        ("antigravity", "Antigravity (AGY)", "AGY"),
        ("codex", "OpenAI Codex", "Codex"),
        ("claude", "Anthropic Claude", "Claude"),
        ("grok", "Grok Bot", "Grok"),
    ];

    let mut providers = Vec::with_capacity(meta.len());
    let mut pending_count = 0_usize;
    let mut agreed_count = 0_usize;

    for (id, label, short) in meta {
        let ai = aihot.get(id);
        let si = si_reset.get(id);
        let st = vendor_status.get(id);

        let pending = ai.map(|x| x.pending.clone()).unwrap_or_default();
        let ai_recent = ai.map(|x| x.recent.clone()).unwrap_or_default();
        let si_latest = si.map(build_si_latest);

        let mut sources_checked = Vec::new();
        if ai.is_some() {
            sources_checked.push("aihot");
        }
        if si.is_some() {
            sources_checked.push("si-reset");
        }
        if st.is_some() {
            sources_checked.push("vendor-status");
        }

        let ai_top = ai_recent.first().cloned();
        let ai_latest_date = ai_top
            .as_ref()
            .and_then(|t| month_day_to_date_str(&t.confirm_time))
            .or_else(|| ai.and_then(|x| x.last_reset_date.clone()));
        let si_date = si.and_then(|s| to_beijing_date_str(s.last_reset_at.as_deref()));

        let mut latest = ai_top.clone().or_else(|| si_latest.clone());
        if let (Some(sd), Some(ad), Some(sl)) = (&si_date, &ai_latest_date, &si_latest) {
            if sd > ad {
                latest = Some(sl.clone());
            }
        }

        let mut ai_tweets = HashSet::new();
        for item in pending.iter().chain(ai_recent.iter()) {
            if let Some(tid) = &item.tweet_id {
                ai_tweets.insert(tid.as_str());
            }
        }

        let mut consensus = "none";
        let mut ahead_source: Option<&str> = None;
        let mut lagging_source: Option<&str> = None;
        let mut compare_note = String::new();

        match (ai, si) {
            (Some(_), Some(si_v)) => {
                let tweet_matched = si_v
                    .tweet_id
                    .as_deref()
                    .is_some_and(|tid| ai_tweets.contains(tid));
                let same_day = matches!((&ai_latest_date, &si_date), (Some(a), Some(s)) if a == s);
                if !pending.is_empty()
                    && (si_date.is_none()
                        || matches!((&ai_latest_date, &si_date), (Some(a), Some(s)) if a >= s))
                {
                    consensus = "ahead";
                    ahead_source = Some("aihot");
                    lagging_source = Some("si-reset");
                    compare_note = format!(
                        "AIHOT 已捕获待生效预告（Si Reset 最近记录为 {}）",
                        si_date.as_deref().unwrap_or("未知")
                    );
                } else if tweet_matched || same_day {
                    consensus = "agreed";
                    compare_note = if tweet_matched {
                        "两源引用同一条官方 X 原帖（交叉核验一致）".to_string()
                    } else {
                        format!(
                            "两源最近重置日期一致（{}）",
                            ai_latest_date.as_deref().unwrap_or("")
                        )
                    };
                } else if matches!((&ai_latest_date, &si_date), (Some(a), Some(s)) if a > s) {
                    consensus = "ahead";
                    ahead_source = Some("aihot");
                    lagging_source = Some("si-reset");
                    compare_note = format!(
                        "AIHOT 更新至 {}，Si Reset 停留在 {}",
                        ai_latest_date.as_deref().unwrap_or(""),
                        si_date.as_deref().unwrap_or("")
                    );
                } else if matches!((&ai_latest_date, &si_date), (Some(a), Some(s)) if s > a) {
                    consensus = "ahead";
                    ahead_source = Some("si-reset");
                    lagging_source = Some("aihot");
                    compare_note = format!(
                        "Si Reset 更新至 {}，AIHOT 停留在 {}",
                        si_date.as_deref().unwrap_or(""),
                        ai_latest_date.as_deref().unwrap_or("")
                    );
                } else {
                    consensus = "single";
                    compare_note = "双源口径时间格式不同，已展示最近有效记录".to_string();
                }
            }
            (Some(_), None) => {
                consensus = "single";
                compare_note = "仅 AIHOT 有该渠道重置记录".to_string();
            }
            (None, Some(_)) => {
                consensus = "single";
                compare_note = "AIHOT 暂不可用，已由 Si Reset 自动接管".to_string();
            }
            (None, None) => {}
        }

        if consensus == "agreed" {
            agreed_count += 1;
        }
        pending_count += pending.len();

        let recent = if !ai_recent.is_empty() {
            ai_recent
        } else {
            si_latest.into_iter().collect()
        };

        providers.push(json!({
            "provider": id,
            "label": label,
            "short": short,
            "pending": pending,
            "latest": latest,
            "recent": recent,
            "calendarUrl": ai.and_then(|x| x.calendar_url.clone()).or_else(|| si.map(|_| "https://si-reset.com/".to_string())),
            "stats": {
                "resetCount90d": ai.and_then(|x| x.reset_count_90d),
                "cardCount90d": ai.and_then(|x| x.card_count_90d),
                "lastResetDate": ai.and_then(|x| x.last_reset_date.clone()).or(si_date.clone()),
                "totalResets": si.and_then(|x| x.total_resets),
                "bankedResets": si.and_then(|x| x.banked_resets),
                "avgIntervalDays": si.and_then(|x| x.avg_interval_days),
            },
            "vendorStatus": st,
            "comparison": {
                "sourcesChecked": sources_checked,
                "consensus": consensus,
                "aheadSource": ahead_source,
                "laggingSource": lagging_source,
                "note": compare_note,
            }
        }));
    }

    json!({
        "pendingCount": pending_count,
        "agreedCount": agreed_count,
        "providers": providers,
    })
}

pub fn fuse_briefing(
    aihot_hot: Vec<Value>,
    aihot_daily: Option<Value>,
    hn: Vec<Value>,
    hf: Vec<Value>,
) -> Value {
    let fallback_active = aihot_hot.is_empty() && aihot_daily.is_none() && (!hn.is_empty() || !hf.is_empty());
    json!({
        "fallbackActive": fallback_active,
        "hotTopics": aihot_hot,
        "daily": aihot_daily,
        "hn": hn,
        "hf": hf,
    })
}

pub fn fuse_deals(
    total_openrouter_models: Option<usize>,
    free_models: Vec<Value>,
    community_deals: Vec<Value>,
    local_channels: Vec<Value>,
) -> Value {
    json!({
        "totalOpenRouterModels": total_openrouter_models,
        "freeCount": free_models.len(),
        "freeModels": free_models,
        "communityDeals": community_deals,
        "localChannels": local_channels,
    })
}
