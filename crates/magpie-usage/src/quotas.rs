use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedQuotaWindow {
    pub name: String,
    pub percent: Option<f64>,
    pub amount: Option<f64>,
    pub limit: Option<f64>,
    pub left: Option<f64>,
    pub unit: Option<String>,
    pub display: Option<String>,
    pub aside: bool,
    pub resets_at: Option<String>,
    pub runs_out: Option<String>,
    pub runs_out_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitNotice {
    pub key: String,
    pub provider: String,
    pub account: Option<String>,
    pub why: String,
    pub status: Option<i64>,
    pub error: String,
    pub at: Option<String>,
    pub age_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQuotaEntry {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub plan: Option<String>,
    pub user: Option<String>,
    pub read_at: Option<String>,
    pub drift: Option<String>,
    pub windows: Vec<NormalizedQuotaWindow>,
    pub limit_notice: Option<LimitNotice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQuotasSnapshot {
    pub providers: Vec<ProviderQuotaEntry>,
    pub limit_notices: Vec<LimitNotice>,
    pub path: Option<String>,
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaRecommendation {
    pub kind: String,
    pub provider: String,
    pub severity: String,
    pub message: String,
}

fn quotas_path(home_dir: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MAGPIE_QUOTAS_JSON") {
        let pb = PathBuf::from(p);
        return pb.exists().then_some(pb);
    }
    let mut candidates = Vec::new();
    if std::env::var_os("MAGPIE_AGENTS_HOME").is_none() {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            candidates.push(PathBuf::from(xdg).join("magpie").join("quotas.json"));
        }
    }
    candidates.push(home_dir.join(".config").join("magpie").join("quotas.json"));
    if std::env::var_os("MAGPIE_AGENTS_HOME").is_none() {
        if let Ok(app) = std::env::var("APPDATA") {
            candidates.push(PathBuf::from(app).join("magpie").join("quotas.json"));
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

fn normalize_window(w: &Value, now_ms: i64) -> NormalizedQuotaWindow {
    let amount = w.get("amount").and_then(|v| v.as_f64()).filter(|n| n.is_finite());
    let limit = w.get("limit").and_then(|v| v.as_f64()).filter(|n| n.is_finite());
    let balance = w.get("balance").and_then(|v| v.as_f64()).filter(|n| n.is_finite());
    let used_num = w.get("used").and_then(|v| v.as_f64()).filter(|n| n.is_finite());

    let mut percent = None;
    if let (Some(a), Some(l)) = (amount, limit) {
        if l > 0.0 {
            percent = Some(((a / l) * 100.0).clamp(0.0, 100.0));
        }
    } else if let Some(u) = used_num {
        if (0.0..=100.0).contains(&u) {
            let is_balance_only = balance.is_some() && limit.is_none() && u == 0.0;
            if !is_balance_only {
                percent = Some(u);
            }
        }
    }

    let runs_out_at = w.get("runsOutAt").and_then(|v| v.as_str()).map(ToString::to_string);
    let runs_out = w
        .get("runsOut")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            runs_out_at.as_ref().and_then(|ts_str| {
                DateTime::parse_from_rfc3339(ts_str).ok().and_then(|dt| {
                    let ts = dt.timestamp_millis();
                    if ts > now_ms {
                        let hrs = (ts - now_ms) as f64 / 3_600_000.0;
                        if hrs < 48.0 {
                            Some(format!("预计 {:.1}h 耗尽", hrs))
                        } else {
                            Some(format!("预计 {} 天耗尽", (hrs / 24.0).round() as i64))
                        }
                    } else {
                        None
                    }
                })
            })
        });

    NormalizedQuotaWindow {
        name: w
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("额度")
            .to_string(),
        percent,
        amount,
        limit,
        left: balance,
        unit: w.get("unit").and_then(|v| v.as_str()).map(ToString::to_string),
        display: w
            .get("display")
            .or_else(|| w.get("text"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        aside: w.get("aside").and_then(|v| v.as_bool()) == Some(true),
        resets_at: w.get("resetsAt").and_then(|v| v.as_str()).map(ToString::to_string),
        runs_out,
        runs_out_at,
    }
}

pub fn read_provider_quotas(home_dir: &Path, now_ms: i64) -> ProviderQuotasSnapshot {
    let q_path = quotas_path(home_dir);
    let root = q_path
        .as_ref()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| home_dir.join(".config").join("magpie"));

    let mut limit_notices = Vec::new();
    if let Ok(raw) = fs::read_to_string(root.join("limit-notices.json")) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
            for (k, entry) in map {
                let raw_key = entry
                    .get("key")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&k)
                    .to_string();
                let mut parts = raw_key.splitn(2, '@');
                let prov = parts.next().unwrap_or("").to_ascii_lowercase();
                let account = parts.next().map(ToString::to_string);
                let at = entry.get("at").and_then(|v| v.as_str()).map(ToString::to_string);
                let age_ms = at
                    .as_ref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| (now_ms - dt.timestamp_millis()).max(0));
                limit_notices.push(LimitNotice {
                    key: raw_key,
                    provider: prov,
                    account,
                    why: entry
                        .get("why")
                        .and_then(|v| v.as_str())
                        .unwrap_or("limit")
                        .to_string(),
                    status: entry.get("status").and_then(|v| v.as_i64()),
                    error: entry
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    at,
                    age_ms,
                });
            }
        }
    }

    let mut recent_notice_by_prov: HashMap<String, LimitNotice> = HashMap::new();
    for n in &limit_notices {
        if !n.provider.is_empty()
            && n.age_ms.is_none_or(|a| a < 86_400_000)
            && !recent_notice_by_prov.contains_key(&n.provider)
        {
            recent_notice_by_prov.insert(n.provider.clone(), n.clone());
        }
    }

    let Some(path) = q_path else {
        return ProviderQuotasSnapshot {
            providers: Vec::new(),
            limit_notices,
            path: None,
            at: None,
        };
    };

    let raw = fs::read_to_string(&path).unwrap_or_default();
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else {
        return ProviderQuotasSnapshot {
            providers: Vec::new(),
            limit_notices,
            path: Some(path.to_string_lossy().into_owned()),
            at: None,
        };
    };

    let mut providers = Vec::new();
    let mut max_at: Option<i64> = None;

    for (id, entry) in map {
        let Some(q) = entry.get("quota") else {
            continue;
        };
        let read_at = q
            .get("readAt")
            .or_else(|| entry.get("at"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
        if let Some(ts) = read_at
            .as_ref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp_millis())
        {
            max_at = Some(max_at.map_or(ts, |m| m.max(ts)));
        }

        let drift = if q.get("windows").is_some_and(|w| !w.is_null() && !w.is_array()) {
            Some("windows-not-array".to_string())
        } else {
            None
        };
        let raw_ws = q
            .get("windows")
            .and_then(|w| w.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let windows = raw_ws
            .iter()
            .filter(|w| w.get("text").and_then(|v| v.as_bool()) != Some(true))
            .map(|w| normalize_window(w, now_ms))
            .collect();
        let prov_id = q
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| id.split('/').next().unwrap_or(&id))
            .to_string();

        providers.push(ProviderQuotaEntry {
            id: id.clone(),
            provider: prov_id.clone(),
            name: q
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&prov_id)
                .to_string(),
            plan: q.get("plan").and_then(|v| v.as_str()).map(ToString::to_string),
            user: q.get("user").and_then(|v| v.as_str()).map(ToString::to_string),
            read_at,
            drift,
            windows,
            limit_notice: recent_notice_by_prov
                .get(&prov_id.to_ascii_lowercase())
                .cloned(),
        });
    }

    providers.sort_by(|a, b| a.provider.cmp(&b.provider).then_with(|| a.user.cmp(&b.user)));

    ProviderQuotasSnapshot {
        providers,
        limit_notices,
        path: Some(path.to_string_lossy().into_owned()),
        at: max_at,
    }
}

pub fn recommend_quotas(snap: &ProviderQuotasSnapshot) -> Vec<QuotaRecommendation> {
    let mut recs = Vec::new();
    let mut flagged = HashSet::new();

    for p in &snap.providers {
        if let Some(notice) = &p.limit_notice {
            if notice.status == Some(429) || notice.why == "rateLimited" {
                flagged.insert(p.provider.clone());
                recs.push(QuotaRecommendation {
                    kind: "rate-limited".to_string(),
                    provider: p.provider.clone(),
                    severity: "critical".to_string(),
                    message: format!("{} 近期触发 429 限流，建议切换至备用渠道。", p.name),
                });
            }
        }
        for w in &p.windows {
            if let Some(used_pct) = w.percent {
                if used_pct >= 85.0 && !flagged.contains(&p.provider) {
                    flagged.insert(p.provider.clone());
                    recs.push(QuotaRecommendation {
                        kind: "at-risk".to_string(),
                        provider: p.provider.clone(),
                        severity: if used_pct >= 95.0 { "critical" } else { "warning" }.to_string(),
                        message: format!("{} ({}) 已用 {:.0}%。", p.name, w.name, used_pct),
                    });
                }
            }
        }
    }

    if !flagged.is_empty() {
        for p in &snap.providers {
            if flagged.contains(&p.provider) {
                continue;
            }
            let has_known_headroom = p
                .windows
                .iter()
                .any(|w| w.percent.is_some_and(|pct| pct < 50.0));
            let healthy = p
                .windows
                .iter()
                .all(|w| w.percent.is_none_or(|pct| pct < 50.0));
            if has_known_headroom && healthy {
                recs.push(QuotaRecommendation {
                    kind: "backup".to_string(),
                    provider: p.provider.clone(),
                    severity: "info".to_string(),
                    message: format!("{} 额度充裕，可作为备用通道。", p.name),
                });
                break;
            }
        }
    }

    recs
}
