use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use magpie_contracts::usage::CostQuality;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRates {
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cache_read: Option<f64>,
    #[serde(default)]
    pub cache_write: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct PriceSnapshot {
    pub effective_from: String,
    pub at_ms: i64,
    pub exact: HashMap<String, ModelRates>,
    pub bare: HashMap<String, Vec<ModelRates>>,
}

#[derive(Debug, Clone)]
pub struct PricedCost {
    pub usd: Option<f64>,
    pub quality: CostQuality,
    pub snapshot_effective_from: Option<String>,
}

fn config_cache_candidates(home_dir: &Path, filename: &str) -> Vec<PathBuf> {
    let mut out = vec![home_dir.join(".cache").join("magpie").join(filename)];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("magpie").join(filename));
    }
    out
}

pub fn pricing_path(home_dir: &Path) -> PathBuf {
    if let Ok(p) = std::env::var("MAGPIE_PRICING_JSON") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    for p in config_cache_candidates(home_dir, "pricing.json") {
        if p.exists() {
            return p;
        }
    }
    home_dir.join(".cache").join("magpie").join("pricing.json")
}

pub fn models_cache_path(home_dir: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MAGPIE_MODELS_JSON") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
        return None;
    }
    config_cache_candidates(home_dir, "models.json")
        .into_iter()
        .find(|p| p.exists())
}

fn build_snapshot(effective_from: String, at_ms: i64, models: &HashMap<String, ModelRates>) -> PriceSnapshot {
    let mut exact = HashMap::new();
    let mut bare: HashMap<String, Vec<ModelRates>> = HashMap::new();
    for (k, v) in models {
        let lower = k.to_ascii_lowercase();
        let tail = lower.rsplit('/').next().unwrap_or(&lower).to_string();
        exact.insert(lower, v.clone());
        bare.entry(tail).or_default().push(v.clone());
    }
    for list in bare.values_mut() {
        list.sort_by(|a, b| a.input.partial_cmp(&b.input).unwrap_or(std::cmp::Ordering::Equal));
    }
    PriceSnapshot {
        effective_from,
        at_ms,
        exact,
        bare,
    }
}

/// Loads sorted immutable pricing snapshots, bootstrapping from `models.json` if `pricing.json` is absent.
pub fn load_snapshots(home_dir: &Path) -> Vec<PriceSnapshot> {
    let p_path = pricing_path(home_dir);
    let mut out = Vec::new();
    if let Ok(raw) = fs::read_to_string(&p_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(arr) = val.get("snapshots").and_then(|v| v.as_array()) {
                for snap in arr {
                    let Some(eff) = snap.get("effectiveFrom").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let Ok(dt) = DateTime::parse_from_rfc3339(eff) else {
                        continue;
                    };
                    let Some(models_val) = snap.get("models") else {
                        continue;
                    };
                    if let Ok(models) =
                        serde_json::from_value::<HashMap<String, ModelRates>>(models_val.clone())
                    {
                        out.push(build_snapshot(
                            eff.to_string(),
                            dt.timestamp_millis(),
                            &models,
                        ));
                    }
                }
            }
        }
    }

    if out.is_empty() {
        if let Some(m_path) = models_cache_path(home_dir) {
            if let (Ok(meta), Ok(raw)) = (fs::metadata(&m_path), fs::read_to_string(&m_path)) {
                if let Ok(Value::Object(providers)) = serde_json::from_str::<Value>(&raw) {
                    let mut models = HashMap::new();
                    for (pid, pv) in providers {
                        let Some(m_obj) = pv.get("models").and_then(|m| m.as_object()) else {
                            continue;
                        };
                        for (mid, mv) in m_obj {
                            let Some(c) = mv.get("cost") else {
                                continue;
                            };
                            let Some(input) = c.get("input").and_then(|v| v.as_f64()) else {
                                continue;
                            };
                            let output = c.get("output").and_then(|v| v.as_f64()).unwrap_or(0.0);
                            let cache_read = c
                                .get("cache_read")
                                .or_else(|| c.get("cache_write"))
                                .and_then(|v| v.as_f64())
                                .or(Some(input));
                            models.insert(
                                format!("{pid}/{mid}"),
                                ModelRates {
                                    input,
                                    output,
                                    cache_read,
                                    cache_write: c.get("cache_write").and_then(|v| v.as_f64()),
                                },
                            );
                        }
                    }
                    if !models.is_empty() {
                        let mtime_secs = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or_else(|| Utc::now().timestamp());
                        let eff = Utc
                            .timestamp_opt(mtime_secs, 0)
                            .single()
                            .unwrap_or_else(Utc::now)
                            .to_rfc3339_opts(SecondsFormat::Millis, true);
                        out.push(build_snapshot(eff, mtime_secs * 1000, &models));
                    }
                }
            }
        }
    }

    out.sort_by_key(|s| s.at_ms);
    out
}

fn lookup_model<'a>(snap: &'a PriceSnapshot, model: &str) -> Option<&'a ModelRates> {
    let lower = model.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if let Some(exact) = snap.exact.get(&lower) {
        return Some(exact);
    }
    let tail = lower.rsplit('/').next().unwrap_or(&lower);
    snap.bare
        .get(tail)
        .and_then(|list| list.get(list.len() / 2))
}

/// Resolves unit pricing at event timestamp `ts_ms` without mutating historical snapshots.
pub fn price_at<'a>(
    snapshots: &'a [PriceSnapshot],
    model: &str,
    ts_ms: i64,
) -> Option<(&'a ModelRates, CostQuality, &'a str)> {
    if snapshots.is_empty() {
        return None;
    }
    let chosen = snapshots.iter().rfind(|s| s.at_ms <= ts_ms);
    match chosen {
        Some(snap) => lookup_model(snap, model)
            .map(|rates| (rates, CostQuality::Backfilled, snap.effective_from.as_str())),
        None => {
            let earliest = &snapshots[0];
            lookup_model(earliest, model).map(|rates| {
                (
                    rates,
                    CostQuality::Approximate,
                    earliest.effective_from.as_str(),
                )
            })
        }
    }
}

pub fn cost_of(
    snapshots: &[PriceSnapshot],
    model: &str,
    tokens_in: u64,
    tokens_out: u64,
    cache_read: u64,
    cache_write: u64,
    upstream_amount: Option<f64>,
    ts_ms: i64,
) -> PricedCost {
    if let Some(amt) = upstream_amount.filter(|a| a.is_finite() && *a >= 0.0) {
        return PricedCost {
            usd: Some(amt),
            quality: CostQuality::Exact,
            snapshot_effective_from: None,
        };
    }

    let Some((rates, quality, eff)) = price_at(snapshots, model, ts_ms) else {
        return PricedCost {
            usd: None,
            quality: CostQuality::Unknown,
            snapshot_effective_from: None,
        };
    };

    let per = 1_000_000.0;
    let usd = (tokens_in as f64 / per) * rates.input
        + (tokens_out as f64 / per) * rates.output
        + (cache_read as f64 / per) * rates.cache_read.unwrap_or(rates.input)
        + (cache_write as f64 / per) * rates.cache_write.unwrap_or(rates.input);

    PricedCost {
        usd: Some(usd),
        quality,
        snapshot_effective_from: Some(eff.to_string()),
    }
}

pub fn cache_saved_of(
    snapshots: &[PriceSnapshot],
    model: &str,
    cache_read: u64,
    ts_ms: i64,
) -> f64 {
    if cache_read == 0 {
        return 0.0;
    }
    let Some((rates, _, _)) = price_at(snapshots, model, ts_ms) else {
        return 0.0;
    };
    let cache_rate = rates.cache_read.unwrap_or(rates.input);
    let diff = rates.input - cache_rate;
    if diff > 0.0 {
        (cache_read as f64 / 1_000_000.0) * diff
    } else {
        0.0
    }
}
