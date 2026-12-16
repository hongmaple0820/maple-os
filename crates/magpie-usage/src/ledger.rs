use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::DateTime;
use magpie_contracts::usage::CostQuality;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::pricing::{cache_saved_of, cost_of, load_snapshots, PriceSnapshot};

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

/// Parsed single ledger row ready for incremental SQLite `usage_ledger` persistence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLedgerEntry {
    pub entry_id: String,
    pub session_id: String,
    pub provider: String,
    pub model: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cost_usd: Option<f64>,
    pub cost_quality: String,
    pub price_snap_at: Option<String>,
    pub observed_at: i64,
    pub cache_saved_usd: f64,
    pub latency_ms: Option<f64>,
    pub ttft_ms: Option<f64>,
    pub is_error: bool,
}

pub fn empty_usage_summary(period: &str, source: &str) -> UsageSummary {
    let (norm_period, _) = period_ms(period);
    UsageSummary {
        period: norm_period.to_string(),
        source: source.to_string(),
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
    }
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

fn cost_quality_str(q: CostQuality) -> &'static str {
    match q {
        CostQuality::Exact => "exact",
        CostQuality::Backfilled => "backfilled",
        CostQuality::Approximate => "approximate",
        CostQuality::Unknown => "unknown",
    }
}

fn parse_usage_json_value(
    j: &Value,
    snapshots: &[PriceSnapshot],
    entry_id: String,
) -> Option<UsageLedgerEntry> {
    let t_str = j.get("t").and_then(|v| v.as_str())?;
    let dt = DateTime::parse_from_rfc3339(t_str).ok()?;
    let at_ms = dt.timestamp_millis();
    if j.get("source").and_then(|v| v.as_str()) == Some("probe")
        || j.get("kind").and_then(|v| v.as_str()) == Some("model_list")
    {
        return None;
    }

    let in_tok = j.get("in").and_then(|v| v.as_u64()).unwrap_or(0);
    let out_tok = j.get("out").and_then(|v| v.as_u64()).unwrap_or(0);
    let cr_tok = j.get("cache_read").and_then(|v| v.as_u64()).unwrap_or(0);
    let cw_tok = j.get("cache_write").and_then(|v| v.as_u64()).unwrap_or(0);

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
    let session_id = j
        .get("session_id")
        .or_else(|| j.get("sessionId"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let upstream_amount = j.get("amount").and_then(|v| v.as_f64());

    let priced_row = cost_of(
        snapshots,
        &model_name,
        in_tok,
        out_tok,
        cr_tok,
        cw_tok,
        upstream_amount,
        at_ms,
    );
    let saved = cache_saved_of(snapshots, &model_name, cr_tok, at_ms);
    let latency_ms = j
        .get("ms")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0);
    let ttft_ms = j
        .get("ttft_ms")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0);
    let is_error = j
        .get("status")
        .and_then(|v| v.as_i64())
        .is_some_and(|s| s >= 400);

    Some(UsageLedgerEntry {
        entry_id,
        session_id,
        provider: provider_name,
        model: model_name,
        tokens_in: in_tok,
        tokens_out: out_tok,
        cache_read: cr_tok,
        cache_write: cw_tok,
        cost_usd: priced_row.usd,
        cost_quality: cost_quality_str(priced_row.quality).to_string(),
        price_snap_at: priced_row.snapshot_effective_from,
        observed_at: at_ms,
        cache_saved_usd: saved,
        latency_ms,
        ttft_ms,
        is_error,
    })
}

/// Incrementally parses newly appended lines from `usage.jsonl` starting at `byte_offset`,
/// preserving honest `cost_usd: None` for unpriced models (never fabricating `$0.00`).
pub fn parse_ledger_incremental(home_dir: &Path, byte_offset: u64) -> (Vec<UsageLedgerEntry>, u64) {
    let Some(path) = ledger_path(home_dir) else {
        return (Vec::new(), byte_offset);
    };
    let Ok(mut file) = File::open(&path) else {
        return (Vec::new(), byte_offset);
    };
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start_offset = if file_len < byte_offset { 0 } else { byte_offset };
    if file_len == start_offset {
        return (Vec::new(), start_offset);
    }
    if file.seek(SeekFrom::Start(start_offset)).is_err() {
        return (Vec::new(), start_offset);
    }

    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return (Vec::new(), start_offset);
    }

    let snapshots = load_snapshots(home_dir);
    let mut entries = Vec::new();
    let mut pos = 0_usize;
    let mut consumed = start_offset;

    while pos < buf.len() {
        let rel_nl = buf[pos..].iter().position(|&b| b == b'\n');
        let (line_end, has_nl) = match rel_nl {
            Some(idx) => (pos + idx + 1, true),
            None => (buf.len(), false),
        };
        let slice = &buf[pos..if has_nl { line_end - 1 } else { line_end }];
        let trimmed = std::str::from_utf8(slice).map(str::trim).unwrap_or("");

        if trimmed.is_empty() {
            consumed = start_offset + line_end as u64;
            pos = line_end;
            continue;
        }

        match serde_json::from_str::<Value>(trimmed) {
            Ok(j) => {
                let entry_offset = start_offset + pos as u64;
                if let Some(entry) =
                    parse_usage_json_value(&j, &snapshots, format!("ul_{entry_offset}"))
                {
                    entries.push(entry);
                }
                consumed = start_offset + line_end as u64;
            }
            Err(_) if !has_nl => {
                // Partial trailing line not yet flushed with newline; retry on next poll.
                break;
            }
            Err(_) => {
                // Malformed complete line; skip over it so incremental tail doesn't stall.
                consumed = start_offset + line_end as u64;
            }
        }
        pos = line_end;
    }

    (entries, consumed)
}

/// Summarizes `~/.config/magpie/usage.jsonl` with immutable event-time pricing and honest `None` costs.
pub fn summarize_tokens(home_dir: &Path, period: &str, now_ms: i64) -> UsageSummary {
    let (norm_period, span_ms) = period_ms(period);
    let from_ms = now_ms - span_ms;
    let Some(path) = ledger_path(home_dir) else {
        return empty_usage_summary(norm_period, "none");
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

    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(j) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(entry) = parse_usage_json_value(&j, &snapshots, format!("line_{idx}")) else {
            continue;
        };
        if entry.observed_at < from_ms {
            continue;
        }

        let req_total = entry.tokens_in + entry.tokens_out + entry.cache_read + entry.cache_write;
        cache_saved_sum += entry.cache_saved_usd;

        match entry.cost_usd {
            Some(usd) => {
                priced += 1;
                priced_usd_sum += usd;
            }
            None => {
                unpriced += 1;
                *unpriced_counts.entry(entry.model.clone()).or_insert(0) += 1;
            }
        }

        totals.requests += 1;
        totals.input += entry.tokens_in;
        totals.output += entry.tokens_out;
        totals.cache_read += entry.cache_read;
        totals.cache_write += entry.cache_write;
        totals.total += req_total;

        let prov_entry = by_provider.entry(entry.provider).or_insert(TokenTotals {
            requests: 0,
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            total: 0,
        });
        prov_entry.requests += 1;
        prov_entry.input += entry.tokens_in;
        prov_entry.output += entry.tokens_out;
        prov_entry.cache_read += entry.cache_read;
        prov_entry.cache_write += entry.cache_write;
        prov_entry.total += req_total;

        let m_entry = model_agg.entry(entry.model).or_insert((0, 0, None));
        m_entry.0 += 1;
        m_entry.1 += req_total;
        if let Some(u) = entry.cost_usd {
            m_entry.2 = Some(m_entry.2.unwrap_or(0.0) + u);
        }

        if let Some(ms) = entry.latency_ms {
            ms_sum += ms;
            ms_cnt += 1;
        }
        if let Some(ttft) = entry.ttft_ms {
            ttft_sum += ttft;
            ttft_cnt += 1;
        }
        if entry.is_error {
            err_cnt += 1;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn incremental_ledger_parses_appended_lines_honestly() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("magpie-ledger-inc-{nanos}"));
        let conf = home.join(".config").join("magpie");
        fs::create_dir_all(&conf).unwrap();
        let jsonl = conf.join("usage.jsonl");

        let prev_env = std::env::var_os("MAGPIE_AGENTS_HOME");
        std::env::set_var("MAGPIE_AGENTS_HOME", &home);

        fs::write(
            &jsonl,
            concat!(
                r#"{"t":"2026-12-08T10:00:00Z","provider":"anthropic","model":"claude-sonnet","in":100,"out":50,"amount":0.25}"#,
                "\n"
            ),
        )
        .unwrap();

        let (batch1, off1) = parse_ledger_incremental(&home, 0);
        assert_eq!(batch1.len(), 1);
        assert_eq!(batch1[0].cost_usd, Some(0.25));
        assert_eq!(batch1[0].cost_quality, "exact");
        assert!(off1 > 0);

        // No new bytes -> empty batch, same offset
        let (empty, off_same) = parse_ledger_incremental(&home, off1);
        assert!(empty.is_empty());
        assert_eq!(off_same, off1);

        // Append unpriced model -> cost_usd MUST stay None, cost_quality == "unknown"
        let mut f = fs::OpenOptions::new().append(true).open(&jsonl).unwrap();
        writeln!(
            f,
            r#"{{"t":"2026-12-08T10:05:00Z","provider":"custom","model":"unpriced-x","in":400,"out":100}}"#
        )
        .unwrap();

        let (batch2, off2) = parse_ledger_incremental(&home, off1);
        assert_eq!(batch2.len(), 1);
        assert_eq!(batch2[0].model, "unpriced-x");
        assert_eq!(batch2[0].cost_usd, None);
        assert_eq!(batch2[0].cost_quality, "unknown");
        assert!(off2 > off1);

        match prev_env {
            Some(v) => std::env::set_var("MAGPIE_AGENTS_HOME", v),
            None => std::env::remove_var("MAGPIE_AGENTS_HOME"),
        }
        let _ = fs::remove_dir_all(&home);
    }
}
