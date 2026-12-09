use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::pricing::{cache_saved_of, cost_of, load_snapshots};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenTotals {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostSummary {
    pub usd: Option<f64>,
    pub cache_saved_usd: f64,
    pub priced: u64,
    pub unpriced: u64,
    pub unpriced_models: Vec<(String, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayHealth {
    pub avg_latency_ms: Option<f64>,
    pub avg_ttft_ms: Option<f64>,
    pub error_count: u64,
    pub error_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUsageItem {
    pub model: String,
    pub requests: u64,
    pub total_tokens: u64,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub period: String,
    pub source: String,
    pub totals: TokenTotals,
    pub cost: CostSummary,
    pub health: GatewayHealth,
    pub by_provider: HashMap<String, TokenTotals>,
    pub by_model: Vec<ModelUsageItem>,
}

pub fn period_ms(period: &str) -> (&'static str, i64) {
    const HOUR: i64 = 3_600_000;
    match period {
        "7d" => ("7d", 7 * 24 * HOUR),
        "30d" => ("30d", 30 * 24 * HOUR),
        "90d" => ("90d", 90 * 24 * HOUR),
        _ => ("24h", 24 * HOUR),
    }
}

pub fn ledger_path(home_dir: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MAGPIE_USAGE_LEDGER") {
        let pb = PathBuf::from(p);
        return pb.exists().then_some(pb);
    }
    let mut dirs = Vec::new();
    if std::env::var_os("MAGPIE_AGENTS_HOME").is_none() {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            dirs.push(PathBuf::from(xdg).join("magpie").join("usage.jsonl"));
        }
    }
    dirs.push(home_dir.join(".config").join("magpie").join("usage.jsonl"));
    if std::env::var_os("MAGPIE_AGENTS_HOME").is_none() {
        if let Ok(appdata) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("magpie").join("usage.jsonl"));
        }
    }
    dirs.into_iter().find(|p| p.exists())
}

/// Summarizes `~/.config/magpie/usage.jsonl` with immutable event-time pricing and honest `None` costs.
pub fn summarize_tokens(home_dir: &Path, period: &str, now_ms: i64) -> UsageSummary {
    let (norm_period, span_ms) = period_ms(period);
    let from_ms = now_ms - span_ms;
    let Some(path) = ledger_path(home_dir) else {
        return UsageSummary {
            period: norm_period.to_string(),
            source: "none".to_string(),
            totals: TokenTotals {
                requests: 0,
                input: 0,
                output: 0,
                cache_read: 0,
                cache_write: 0,
                total: 0,
            },
            cost: CostSummary {
                usd: None,
                cache_saved_usd: 0.0,
                priced: 0,
                unpriced: 0,
                unpriced_models: Vec::new(),
            },
            health: GatewayHealth {
                avg_latency_ms: None,
                avg_ttft_ms: None,
                error_count: 0,
                error_rate: None,
            },
            by_provider: HashMap::new(),
            by_model: Vec::new(),
        };
    };

    let text = fs::read_to_string(&path).unwrap_or_default();
    let snapshots = load_snapshots(home_dir);

    let mut totals = TokenTotals {
        requests: 0,
        input: 0,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        total: 0,
    };
    let mut priced_usd_sum = 0.0_f64;
    let mut cache_saved_sum = 0.0_f64;
    let mut priced = 0_u64;
    let mut unpriced = 0_u64;
    let mut unpriced_counts: HashMap<String, u64> = HashMap::new();
    let mut ms_sum = 0.0_f64;
    let mut ms_cnt = 0_u64;
    let mut ttft_sum = 0.0_f64;
    let mut ttft_cnt = 0_u64;
    let mut err_cnt = 0_u64;
    let mut by_provider: HashMap<String, TokenTotals> = HashMap::new();
    let mut model_agg: HashMap<String, (u64, u64, Option<f64>)> = HashMap::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(j) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(t_str) = j.get("t").and_then(|v| v.as_str()) else {
            continue;
        };
        let Ok(dt) = DateTime::parse_from_rfc3339(t_str) else {
            continue;
        };
        let at_ms = dt.timestamp_millis();
        if at_ms < from_ms {
            continue;
        }
        if j.get("source").and_then(|v| v.as_str()) == Some("probe")
            || j.get("kind").and_then(|v| v.as_str()) == Some("model_list")
        {
            continue;
        }

        let in_tok = j.get("in").and_then(|v| v.as_u64()).unwrap_or(0);
        let out_tok = j.get("out").and_then(|v| v.as_u64()).unwrap_or(0);
        let cr_tok = j.get("cache_read").and_then(|v| v.as_u64()).unwrap_or(0);
        let cw_tok = j.get("cache_write").and_then(|v| v.as_u64()).unwrap_or(0);
        let req_total = in_tok + out_tok + cr_tok + cw_tok;

        let model_name = j
            .get("served")
            .or_else(|| j.get("model"))
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let provider_name = j
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let upstream_amount = j.get("amount").and_then(|v| v.as_f64());

        let priced_row = cost_of(
            &snapshots,
            &model_name,
            in_tok,
            out_tok,
            cr_tok,
            cw_tok,
            upstream_amount,
            at_ms,
        );
        let saved = cache_saved_of(&snapshots, &model_name, cr_tok, at_ms);
        cache_saved_sum += saved;

        match priced_row.usd {
            Some(usd) => {
                priced += 1;
                priced_usd_sum += usd;
            }
            None => {
                unpriced += 1;
                *unpriced_counts.entry(model_name.clone()).or_insert(0) += 1;
            }
        }

        totals.requests += 1;
        totals.input += in_tok;
        totals.output += out_tok;
        totals.cache_read += cr_tok;
        totals.cache_write += cw_tok;
        totals.total += req_total;

        let prov_entry = by_provider.entry(provider_name).or_insert(TokenTotals {
            requests: 0,
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            total: 0,
        });
        prov_entry.requests += 1;
        prov_entry.input += in_tok;
        prov_entry.output += out_tok;
        prov_entry.cache_read += cr_tok;
        prov_entry.cache_write += cw_tok;
        prov_entry.total += req_total;

        let m_entry = model_agg.entry(model_name).or_insert((0, 0, None));
        m_entry.0 += 1;
        m_entry.1 += req_total;
        if let Some(u) = priced_row.usd {
            m_entry.2 = Some(m_entry.2.unwrap_or(0.0) + u);
        }

        if let Some(ms) = j.get("ms").and_then(|v| v.as_f64()).filter(|v| v.is_finite() && *v >= 0.0) {
            ms_sum += ms;
            ms_cnt += 1;
        }
        if let Some(ttft) = j.get("ttft_ms").and_then(|v| v.as_f64()).filter(|v| v.is_finite() && *v >= 0.0) {
            ttft_sum += ttft;
            ttft_cnt += 1;
        }
        if let Some(status) = j.get("status").and_then(|v| v.as_i64()) {
            if status >= 400 {
                err_cnt += 1;
            }
        }
    }

    let mut unpriced_models: Vec<(String, u64)> = unpriced_counts.into_iter().collect();
    unpriced_models.sort_by(|a, b| b.1.cmp(&a.1));
    unpriced_models.truncate(6);

    let mut by_model: Vec<ModelUsageItem> = model_agg
        .into_iter()
        .map(|(model, (requests, total_tokens, cost_usd))| ModelUsageItem {
            model,
            requests,
            total_tokens,
            cost_usd,
        })
        .collect();
    by_model.sort_by(|a, b| b.total_tokens.cmp(&a.total_tokens));

    UsageSummary {
        period: norm_period.to_string(),
        source: "magpie-ledger".to_string(),
        totals: totals.clone(),
        cost: CostSummary {
            usd: if priced > 0 { Some(priced_usd_sum) } else { None },
            cache_saved_usd: cache_saved_sum,
            priced,
            unpriced,
            unpriced_models,
        },
        health: GatewayHealth {
            avg_latency_ms: (ms_cnt > 0).then(|| ms_sum / ms_cnt as f64),
            avg_ttft_ms: (ttft_cnt > 0).then(|| ttft_sum / ttft_cnt as f64),
            error_count: err_cnt,
            error_rate: (totals.requests > 0).then(|| err_cnt as f64 / totals.requests as f64),
        },
        by_provider,
        by_model,
    }
}
